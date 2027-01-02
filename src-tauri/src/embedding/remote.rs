use std::sync::OnceLock;
use std::time::{Duration, Instant};

use reqwest::redirect::Policy;
use reqwest::Client;
use serde::Serialize;
use serde_json::Value;

use crate::embedding::preprocess::{probe_image, PreparedImage};
use crate::embedding::profile::{EmbeddingProfileConfig, RerankProfileConfig};
use crate::embedding::template::{
    extract_embedding, extract_rerank_scores, l2_normalize, normalize_origin, render_document,
    render_embedding_image_body, render_embedding_text_body, render_headers, render_rerank_body,
    render_url, HeaderRender, HeaderTemplate, ImagePayload, MAX_RERANK_REQUEST_BYTES,
};
use crate::error::AppError;

pub const MAX_RESPONSE_BYTES: usize = 8 * 1024 * 1024;
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
pub const IMAGE_TIMEOUT: Duration = Duration::from_secs(30);
pub const QUERY_TIMEOUT: Duration = Duration::from_secs(15);
pub const RERANK_TIMEOUT: Duration = Duration::from_secs(20);

fn client() -> Result<&'static Client, AppError> {
    static CLIENT: OnceLock<Result<Client, String>> = OnceLock::new();
    let built = CLIENT.get_or_init(|| {
        Client::builder()
            .redirect(Policy::none())
            .connect_timeout(CONNECT_TIMEOUT)
            .build()
            .map_err(|e| e.to_string())
    });
    built
        .as_ref()
        .map_err(|_| AppError::new("embeddingHttpError"))
}

#[derive(Debug)]
pub struct RemoteFailure {
    pub error: AppError,
    pub transient: bool,
    pub retry_after: Option<Duration>,
}

impl RemoteFailure {
    fn permanent(code: &str) -> Self {
        Self {
            error: AppError::new(code),
            transient: false,
            retry_after: None,
        }
    }

    fn transient(code: &str) -> Self {
        Self {
            error: AppError::new(code),
            transient: true,
            retry_after: None,
        }
    }
}

fn status_failure(
    status: reqwest::StatusCode,
    headers: &reqwest::header::HeaderMap,
) -> RemoteFailure {
    let code = status.as_u16();
    if (300..400).contains(&code) {
        return RemoteFailure {
            error: AppError::with_detail("embeddingEndpointForbidden", "redirect"),
            transient: false,
            retry_after: None,
        };
    }
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        return RemoteFailure {
            error: AppError::with_detail("embeddingUnauthorized", code),
            transient: false,
            retry_after: None,
        };
    }
    if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        let retry_after = headers
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<u64>().ok())
            .map(Duration::from_secs);
        return RemoteFailure {
            error: AppError::with_detail("embeddingRateLimited", code),
            transient: true,
            retry_after,
        };
    }
    if status == reqwest::StatusCode::REQUEST_TIMEOUT || status.is_server_error() {
        return RemoteFailure {
            error: AppError::with_detail("embeddingHttpError", code),
            transient: true,
            retry_after: None,
        };
    }
    RemoteFailure {
        error: AppError::with_detail("embeddingHttpError", code),
        transient: false,
        retry_after: None,
    }
}

async fn send_http(
    url_template: &str,
    model: &str,
    headers_template: &[HeaderTemplate],
    api_key: &str,
    body: String,
    timeout: Duration,
) -> Result<Value, RemoteFailure> {
    if api_key.is_empty() {
        return Err(RemoteFailure::permanent("embeddingApiKeyMissing"));
    }
    let url_text = render_url(url_template, model).map_err(|e| RemoteFailure {
        error: AppError::with_detail("invalidEmbeddingTemplate", e),
        transient: false,
        retry_after: None,
    })?;
    let url = url::Url::parse(&url_text)
        .map_err(|_| RemoteFailure::permanent("invalidEmbeddingTemplate"))?;
    let expected_origin = normalize_origin(url_template)
        .map_err(|_| RemoteFailure::permanent("invalidEmbeddingTemplate"))?;
    let actual_origin = format!("{}://{}", url.scheme(), url.host_str().unwrap_or_default());
    let actual_origin = match url.port() {
        Some(port) => format!("{actual_origin}:{port}"),
        None => actual_origin,
    };
    if actual_origin != expected_origin {
        return Err(RemoteFailure::permanent("embeddingEndpointForbidden"));
    }
    let headers =
        render_headers(headers_template, &HeaderRender { api_key, model }).map_err(|e| {
            RemoteFailure {
                error: e,
                transient: false,
                retry_after: None,
            }
        })?;
    let client = client().map_err(|e| RemoteFailure {
        error: e,
        transient: false,
        retry_after: None,
    })?;
    let mut request = client.post(url).timeout(timeout).body(body);
    for (name, value) in headers {
        request = request.header(name.as_str(), value);
    }
    let response = request.send().await.map_err(|e| {
        if e.is_timeout() {
            RemoteFailure::transient("embeddingTimeout")
        } else {
            RemoteFailure::transient("embeddingHttpError")
        }
    })?;
    let status = response.status();
    if !status.is_success() {
        return Err(status_failure(status, response.headers()));
    }
    let mut bytes = Vec::new();
    let mut stream = response;
    while let Some(chunk) = stream.chunk().await.map_err(|e| {
        if e.is_timeout() {
            RemoteFailure::transient("embeddingTimeout")
        } else {
            RemoteFailure::transient("embeddingHttpError")
        }
    })? {
        if bytes.len().saturating_add(chunk.len()) > MAX_RESPONSE_BYTES {
            return Err(RemoteFailure::permanent("embeddingInvalidResponse"));
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice::<Value>(&bytes)
        .map_err(|_| RemoteFailure::permanent("embeddingInvalidResponse"))
}

async fn send(
    profile: &EmbeddingProfileConfig,
    api_key: &str,
    body: String,
    timeout: Duration,
) -> Result<Value, RemoteFailure> {
    let effective = profile.effective_template();
    send_http(
        &effective.request.url,
        &profile.model,
        &effective.request.headers,
        api_key,
        body,
        timeout,
    )
    .await
}

fn parse_embedding(
    profile: &EmbeddingProfileConfig,
    response: &Value,
) -> Result<Vec<f32>, AppError> {
    let effective = profile.effective_template();
    let mut vector = extract_embedding(response, &effective.response.embedding_path, profile.dim)?;
    l2_normalize(&mut vector)?;
    Ok(vector)
}

pub async fn embed_image(
    profile: &EmbeddingProfileConfig,
    api_key: &str,
    image: &PreparedImage,
) -> Result<Vec<f32>, RemoteFailure> {
    let effective = profile.effective_template();
    let body = render_embedding_image_body(
        &effective.request,
        &profile.model,
        profile.dim,
        &profile.doc_instruction,
        &ImagePayload {
            base64: &image.base64,
            data_url: &image.data_url,
            mime: &image.mime,
        },
    )
    .map_err(|error| RemoteFailure {
        error,
        transient: false,
        retry_after: None,
    })?;
    let response = send(profile, api_key, body, IMAGE_TIMEOUT).await?;
    parse_embedding(profile, &response).map_err(|error| RemoteFailure {
        error,
        transient: false,
        retry_after: None,
    })
}

pub async fn embed_text(
    profile: &EmbeddingProfileConfig,
    api_key: &str,
    text: &str,
) -> Result<Vec<f32>, RemoteFailure> {
    let effective = profile.effective_template();
    let body = render_embedding_text_body(
        &effective.request,
        &profile.model,
        profile.dim,
        &profile.query_instruction,
        text,
    )
    .map_err(|error| RemoteFailure {
        error,
        transient: false,
        retry_after: None,
    })?;
    let response = send(profile, api_key, body, QUERY_TIMEOUT).await?;
    parse_embedding(profile, &response).map_err(|error| RemoteFailure {
        error,
        transient: false,
        retry_after: None,
    })
}

/// Compute rerank relevance scores for a query against prepared candidate
/// images. Candidate order is preserved: returned scores map 1:1 to `images`.
/// No automatic retries; total request size is bounded during construction.
pub async fn rerank_images(
    config: &RerankProfileConfig,
    api_key: &str,
    query: &str,
    images: &[PreparedImage],
) -> Result<Vec<f32>, RemoteFailure> {
    if images.is_empty() {
        return Err(RemoteFailure::permanent("rerankInvalidResponse"));
    }
    let effective = config.effective_template();
    let mut documents = Vec::with_capacity(images.len());
    let mut document_bytes = 0usize;
    for image in images {
        let payload = ImagePayload {
            base64: &image.base64,
            data_url: &image.data_url,
            mime: &image.mime,
        };
        let doc =
            render_document(&effective.request.document_template, &payload).map_err(|error| {
                RemoteFailure {
                    error,
                    transient: false,
                    retry_after: None,
                }
            })?;
        document_bytes = document_bytes.saturating_add(doc.len());
        if document_bytes >= MAX_RERANK_REQUEST_BYTES {
            return Err(RemoteFailure::permanent("rerankRequestTooLarge"));
        }
        documents.push(doc);
    }
    let body = render_rerank_body(
        &effective,
        &config.model,
        &config.instruction,
        query,
        &documents,
    )
    .map_err(|error| RemoteFailure {
        error,
        transient: false,
        retry_after: None,
    })?;
    let response = send_http(
        &effective.request.url,
        &config.model,
        &effective.request.headers,
        api_key,
        body,
        RERANK_TIMEOUT,
    )
    .await?;
    extract_rerank_scores(&response, &effective.response, images.len()).map_err(|error| {
        RemoteFailure {
            error,
            transient: false,
            retry_after: None,
        }
    })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RerankTestResult {
    pub count: u32,
    pub origin: String,
    pub ms: u64,
}

/// Test a rerank profile with program-generated probe images. Never reads
/// user images. Verifies response score and index coverage.
pub async fn test_rerank_profile(
    config: &RerankProfileConfig,
    api_key: &str,
) -> Result<RerankTestResult, RemoteFailure> {
    let origin = config.origin().map_err(|error| RemoteFailure {
        error,
        transient: false,
        retry_after: None,
    })?;
    let images = [
        probe_image().map_err(|error| RemoteFailure {
            error,
            transient: false,
            retry_after: None,
        })?,
        probe_image().map_err(|error| RemoteFailure {
            error,
            transient: false,
            retry_after: None,
        })?,
    ];
    let started = Instant::now();
    rerank_images(config, api_key, "sample query", &images).await?;
    let ms = started.elapsed().as_millis() as u64;
    Ok(RerankTestResult {
        count: images.len() as u32,
        origin,
        ms,
    })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TestResult {
    pub dim: u32,
    pub origin: String,
    pub image_ms: u64,
    pub text_ms: u64,
}

/// Test a profile with a program-generated probe image and sample text.
/// Never reads user images.
pub async fn test_profile(
    profile: &EmbeddingProfileConfig,
    api_key: &str,
) -> Result<TestResult, RemoteFailure> {
    let origin = profile.origin().map_err(|error| RemoteFailure {
        error,
        transient: false,
        retry_after: None,
    })?;
    let image = probe_image().map_err(|error| RemoteFailure {
        error,
        transient: false,
        retry_after: None,
    })?;
    let started = Instant::now();
    embed_image(profile, api_key, &image).await?;
    let image_ms = started.elapsed().as_millis() as u64;
    let started = Instant::now();
    embed_text(profile, api_key, "sample query").await?;
    let text_ms = started.elapsed().as_millis() as u64;
    Ok(TestResult {
        dim: profile.dim,
        origin,
        image_ms,
        text_ms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::embedding::catalog::find_embedding_preset;
    use crate::embedding::profile::EmbeddingProfileConfig;

    #[test]
    fn status_classification_matches_error_policy() {
        let empty = reqwest::header::HeaderMap::new();
        let redirect = status_failure(reqwest::StatusCode::FOUND, &empty);
        assert!(!redirect.transient);
        assert_eq!(redirect.error.code, "embeddingEndpointForbidden");
        let auth = status_failure(reqwest::StatusCode::UNAUTHORIZED, &empty);
        assert!(!auth.transient);
        assert_eq!(auth.error.code, "embeddingUnauthorized");
        let rate = status_failure(reqwest::StatusCode::TOO_MANY_REQUESTS, &empty);
        assert!(rate.transient);
        assert_eq!(rate.error.code, "embeddingRateLimited");
        let server = status_failure(reqwest::StatusCode::BAD_GATEWAY, &empty);
        assert!(server.transient);
        let bad = status_failure(reqwest::StatusCode::BAD_REQUEST, &empty);
        assert!(!bad.transient);
        assert_eq!(bad.error.code, "embeddingHttpError");
        assert!(!bad.error.to_string().contains("secret"));
    }

    #[test]
    fn origin_normalization_omits_default_ports_and_rejects_lan_http() {
        let config = EmbeddingProfileConfig::from_preset(
            find_embedding_preset("siliconflow-qwen3-vl-embedding-8b").unwrap(),
        );
        assert_eq!(config.origin().unwrap(), "https://api.siliconflow.cn");
        assert_eq!(
            normalize_origin("https://example.com:443/v1").unwrap(),
            "https://example.com"
        );
        assert_eq!(
            normalize_origin("http://127.0.0.1:8080/v1").unwrap(),
            "http://127.0.0.1:8080"
        );
        assert!(normalize_origin("http://192.168.1.2/v1").is_err());
        assert!(normalize_origin("https://example.com/v1#frag").is_err());
    }
}

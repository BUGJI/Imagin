//! Remote request templates: pure data, single-pass placeholder rendering and
//! response path extraction. Templates never execute scripts or read host data.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::AppError;

pub const API_KEY: &str = "api_key";
pub const MODEL: &str = "model";
pub const TEXT: &str = "text";
pub const IMAGE_BASE64: &str = "image_base64";
pub const IMAGE_DATA_URL: &str = "image_data_url";
pub const IMAGE_MIME: &str = "image_mime";
pub const INSTRUCTION: &str = "instruction";
pub const DIMENSIONS: &str = "dimensions";
pub const QUERY: &str = "query";
pub const DOCUMENTS: &str = "documents";

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct EmbeddingDefaults {
    pub dim: u32,
    pub query_instruction: String,
    pub doc_instruction: String,
    pub max_side: u32,
    pub format: String,
    pub quality: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HeaderTemplate {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct EmbeddingRequestTemplate {
    pub url: String,
    #[serde(default)]
    pub headers: Vec<HeaderTemplate>,
    pub image_body: String,
    pub text_body: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct EmbeddingResponseTemplate {
    pub embedding_path: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum VerificationState {
    Unverified,
    EndpointVerified,
    QualityVerified,
}

impl VerificationState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unverified => "unverified",
            Self::EndpointVerified => "endpointVerified",
            Self::QualityVerified => "qualityVerified",
        }
    }
}

/// Resolve the three-state verification status. `verified_at` is the legacy
/// quality-verification timestamp kept for backwards compatibility.
pub fn resolve_verification_state(
    verified_at: Option<&str>,
    endpoint_verified_at: Option<&str>,
    quality_verified_at: Option<&str>,
) -> VerificationState {
    if quality_verified_at.is_some() || verified_at.is_some() {
        VerificationState::QualityVerified
    } else if endpoint_verified_at.is_some() {
        VerificationState::EndpointVerified
    } else {
        VerificationState::Unverified
    }
}

/// Per-model similarity threshold calibration metadata. `source` is
/// `"evaluated"` only when produced by the acceptance dataset; `"provisional"`
/// values must not be presented as empirically calibrated.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ThresholdCalibration {
    pub recommended: f32,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub evaluated_at: Option<String>,
    #[serde(default)]
    pub dataset_version: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub deployment_revision: Option<String>,
    #[serde(default)]
    pub strategy: Option<String>,
    #[serde(default)]
    pub summary: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct EmbeddingTemplate {
    pub schema_version: u32,
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub modalities: Vec<String>,
    pub model: String,
    pub deployment_revision: String,
    #[serde(default)]
    pub defaults: EmbeddingDefaults,
    pub request: EmbeddingRequestTemplate,
    pub response: EmbeddingResponseTemplate,
    #[serde(default)]
    pub docs_url: Option<String>,
    #[serde(default)]
    pub verified_at: Option<String>,
    #[serde(default)]
    pub endpoint_verified_at: Option<String>,
    #[serde(default)]
    pub quality_verified_at: Option<String>,
    #[serde(default)]
    pub verification_summary: Option<String>,
    #[serde(default)]
    pub threshold_calibration: Option<ThresholdCalibration>,
}

impl EmbeddingTemplate {
    pub fn verification_state(&self) -> VerificationState {
        resolve_verification_state(
            self.verified_at.as_deref(),
            self.endpoint_verified_at.as_deref(),
            self.quality_verified_at.as_deref(),
        )
    }

    pub fn recommended_min_similarity(&self) -> Option<f32> {
        self.threshold_calibration.as_ref().map(|c| c.recommended)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RerankDefaults {
    #[serde(default)]
    pub instruction: String,
    #[serde(default = "default_max_side")]
    pub max_side: u32,
    #[serde(default = "default_format")]
    pub format: String,
    #[serde(default = "default_quality")]
    pub quality: u8,
}

impl Default for RerankDefaults {
    fn default() -> Self {
        Self {
            instruction: String::new(),
            max_side: 512,
            format: default_format(),
            quality: 80,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RerankRequestTemplate {
    pub url: String,
    #[serde(default)]
    pub headers: Vec<HeaderTemplate>,
    pub body: String,
    pub document_template: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RerankResponseTemplate {
    pub list_path: String,
    pub score_path: String,
    pub index_path: String,
    pub order: String,
    pub score_transform: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RerankTemplate {
    pub schema_version: u32,
    pub id: String,
    pub name: String,
    pub model: String,
    pub deployment_revision: String,
    #[serde(default)]
    pub defaults: RerankDefaults,
    pub request: RerankRequestTemplate,
    pub response: RerankResponseTemplate,
    #[serde(default)]
    pub docs_url: Option<String>,
    #[serde(default)]
    pub verified_at: Option<String>,
    #[serde(default)]
    pub endpoint_verified_at: Option<String>,
    #[serde(default)]
    pub quality_verified_at: Option<String>,
    #[serde(default)]
    pub verification_summary: Option<String>,
}

impl RerankTemplate {
    pub fn verification_state(&self) -> VerificationState {
        resolve_verification_state(
            self.verified_at.as_deref(),
            self.endpoint_verified_at.as_deref(),
            self.quality_verified_at.as_deref(),
        )
    }
}

fn default_max_side() -> u32 {
    768
}

fn default_format() -> String {
    "jpeg".to_string()
}

fn default_quality() -> u8 {
    85
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Literal(String),
    Placeholder(String),
}

fn is_ident_start(b: u8) -> bool {
    b.is_ascii_lowercase()
}

fn is_ident_continue(b: u8) -> bool {
    b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'
}

/// Parse `{name}` placeholders and `{{name}}` literals. Anything that is not
/// a valid placeholder syntax is emitted unchanged (JSON object braces stay intact).
fn tokenize(input: &str) -> Result<Vec<Token>, String> {
    let bytes = input.as_bytes();
    let mut tokens = Vec::new();
    let mut literal = String::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'{' {
            let ch = input[i..].chars().next().unwrap();
            literal.push(ch);
            i += ch.len_utf8();
            continue;
        }
        // `{{name}}` is a literal `{name}`.
        if i + 1 < bytes.len() && bytes[i + 1] == b'{' {
            if let Some((name, end)) = parse_placeholder(input, i + 1) {
                if end < bytes.len() && bytes[end] == b'}' {
                    if !literal.is_empty() {
                        tokens.push(Token::Literal(std::mem::take(&mut literal)));
                    }
                    tokens.push(Token::Literal(format!("{{{name}}}")));
                    i = end + 1;
                    continue;
                }
            }
            literal.push('{');
            i += 1;
            continue;
        }
        if let Some((name, end)) = parse_placeholder(input, i) {
            if !literal.is_empty() {
                tokens.push(Token::Literal(std::mem::take(&mut literal)));
            }
            tokens.push(Token::Placeholder(name.to_string()));
            i = end;
            continue;
        }
        literal.push('{');
        i += 1;
    }
    if !literal.is_empty() {
        tokens.push(Token::Literal(literal));
    }
    Ok(tokens)
}

/// Parses `{name}` starting at `start` (which must point at `{`). Returns the
/// identifier and the byte index just after the closing `}`.
fn parse_placeholder(input: &str, start: usize) -> Option<(&str, usize)> {
    let bytes = input.as_bytes();
    if bytes.get(start) != Some(&b'{') {
        return None;
    }
    let first = *bytes.get(start + 1)?;
    if !is_ident_start(first) {
        return None;
    }
    let mut end = start + 2;
    while end < bytes.len() && is_ident_continue(bytes[end]) {
        end += 1;
    }
    if bytes.get(end) != Some(&b'}') {
        return None;
    }
    Some((&input[start + 1..end], end + 1))
}

pub fn placeholders(input: &str) -> Result<HashSet<String>, String> {
    let mut names = HashSet::new();
    for token in tokenize(input)? {
        if let Token::Placeholder(name) = token {
            names.insert(name);
        }
    }
    Ok(names)
}

/// Escapes text for insertion inside a JSON string without surrounding quotes.
pub fn json_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                use std::fmt::Write;
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out
}

/// Render a text template. Placeholders are replaced single-pass; values are
/// never re-scanned. `escape_json` controls JSON string escaping for body use.
pub fn render_text(
    input: &str,
    values: &[(String, String)],
    escape_json: bool,
    allowed: &HashSet<String>,
) -> Result<String, String> {
    let mut out = String::with_capacity(input.len());
    for token in tokenize(input)? {
        match token {
            Token::Literal(text) => out.push_str(&text),
            Token::Placeholder(name) => {
                if !allowed.contains(&name) {
                    return Err(format!("placeholderNotAllowed:{name}"));
                }
                let Some((_, value)) = values.iter().find(|(key, _)| key == &name) else {
                    return Err(format!("placeholderMissing:{name}"));
                };
                if escape_json {
                    out.push_str(&json_escape(value));
                } else {
                    out.push_str(value);
                }
            }
        }
    }
    Ok(out)
}

/// Check that a raw-JSON placeholder is not placed inside a JSON string literal.
fn check_raw_placeholders(template: &str, raw_names: &[&str]) -> Result<(), String> {
    let tokens = tokenize(template)?;
    let mut in_string = false;
    let mut escaped = false;
    for token in tokens {
        match token {
            Token::Placeholder(name) => {
                if raw_names.contains(&name.as_str()) && in_string {
                    return Err(format!("rawPlaceholderInString:{name}"));
                }
            }
            Token::Literal(text) => {
                for ch in text.chars() {
                    if in_string {
                        if escaped {
                            escaped = false;
                        } else if ch == '\\' {
                            escaped = true;
                        } else if ch == '"' {
                            in_string = false;
                        }
                    } else if ch == '"' {
                        in_string = true;
                    }
                }
            }
        }
    }
    Ok(())
}

/// Returns the identifier after the last path segment of a URL, used only for
/// error messages and origin calculation is done elsewhere.
pub fn normalize_origin(raw: &str) -> Result<String, String> {
    let url = url::Url::parse(raw).map_err(|_| "invalidUrl".to_string())?;
    validate_url(&url)?;
    let mut origin = format!(
        "{}://{}",
        url.scheme(),
        url.host_str().ok_or_else(|| "invalidUrl".to_string())?
    );
    if let Some(port) = url.port() {
        origin.push(':');
        origin.push_str(&port.to_string());
    }
    Ok(origin)
}

fn is_loopback_host(host: &url::Host<&str>) -> bool {
    match host {
        url::Host::Domain(name) => name.eq_ignore_ascii_case("localhost"),
        url::Host::Ipv4(ip) => ip.is_loopback(),
        url::Host::Ipv6(ip) => ip.is_loopback(),
    }
}

pub fn validate_url(url: &url::Url) -> Result<(), String> {
    if !url.username().is_empty() || url.password().is_some() {
        return Err("urlUserInfo".to_string());
    }
    if url.fragment().is_some() {
        return Err("urlFragment".to_string());
    }
    let Some(host) = url.host() else {
        return Err("invalidUrl".to_string());
    };
    match url.scheme() {
        "https" => Ok(()),
        "http" => {
            if is_loopback_host(&host) {
                Ok(())
            } else {
                Err("endpointForbidden".to_string())
            }
        }
        _ => Err("endpointForbidden".to_string()),
    }
}

fn encode_url_value(value: &str) -> String {
    percent_encoding::utf8_percent_encode(value, percent_encoding::NON_ALPHANUMERIC).to_string()
}

fn valid_header_name(name: &str) -> bool {
    !name.is_empty()
        && name.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(
                    b,
                    b'!' | b'#'
                        | b'$'
                        | b'%'
                        | b'&'
                        | b'\''
                        | b'*'
                        | b'+'
                        | b'-'
                        | b'.'
                        | b'^'
                        | b'_'
                        | b'`'
                        | b'|'
                        | b'~'
                )
        })
}

fn header_safe(value: &str) -> bool {
    !value.chars().any(|c| c.is_control())
}

pub fn validate_embedding_template(template: &EmbeddingTemplate) -> Result<(), String> {
    validate_embedding_fields(
        &template.request,
        &template.defaults,
        &template.model,
        &template.deployment_revision,
    )
}

pub fn validate_embedding_fields(
    request: &EmbeddingRequestTemplate,
    defaults: &EmbeddingDefaults,
    model: &str,
    deployment_revision: &str,
) -> Result<(), String> {
    if model.trim().is_empty() {
        return Err("modelRequired".to_string());
    }
    if deployment_revision.trim().is_empty() {
        return Err("deploymentRevisionRequired".to_string());
    }
    if !(1..=8192).contains(&defaults.dim) {
        return Err("invalidDimension".to_string());
    }
    if !(224..=2048).contains(&defaults.max_side) {
        return Err("invalidMaxSide".to_string());
    }
    if !matches!(defaults.format.as_str(), "jpeg" | "png" | "webp") {
        return Err("invalidImageFormat".to_string());
    }
    if !(60..=95).contains(&defaults.quality) {
        return Err("invalidQuality".to_string());
    }
    if !model.chars().all(|c| !c.is_control()) {
        return Err("modelInvalid".to_string());
    }

    // URL: only model placeholder allowed, and must be safe after rendering.
    let url_names = placeholders(&request.url)?;
    let url_allowed: HashSet<String> = [MODEL.to_string()].into_iter().collect();
    for name in &url_names {
        if !url_allowed.contains(name) {
            return Err(format!("placeholderNotAllowedInUrl:{name}"));
        }
    }
    let sample_url = render_url(&request.url, model)?;
    let parsed = url::Url::parse(&sample_url).map_err(|_| "invalidUrl".to_string())?;
    validate_url(&parsed)?;

    // Headers: names fixed tokens; values allow api_key and model.
    let header_allowed: HashSet<String> = [API_KEY.to_string(), MODEL.to_string()]
        .into_iter()
        .collect();
    let mut auth_headers = 0usize;
    for header in &request.headers {
        if header.name.contains('{') || !valid_header_name(&header.name) {
            return Err("invalidHeaderName".to_string());
        }
        let names = placeholders(&header.value)?;
        for name in &names {
            if !header_allowed.contains(name) {
                return Err(format!("placeholderNotAllowedInHeader:{name}"));
            }
        }
        let is_auth = names.contains(API_KEY);
        if is_auth {
            // API key must be the whole credential value, not mixed into arbitrary headers.
            auth_headers += 1;
        }
        let sample = render_header_value(&header.value, Some("sample-key"), model)?;
        if !header_safe(&sample) {
            return Err("headerControlCharacter".to_string());
        }
    }
    if auth_headers == 0 {
        return Err("authHeaderRequired".to_string());
    }
    if auth_headers > 1 {
        return Err("multipleAuthHeaders".to_string());
    }

    // Bodies: no api_key; escape JSON text placeholders; raw JSON for dimensions.
    let image_allowed: HashSet<String> = [
        MODEL,
        IMAGE_BASE64,
        IMAGE_DATA_URL,
        IMAGE_MIME,
        INSTRUCTION,
        DIMENSIONS,
    ]
    .into_iter()
    .map(String::from)
    .collect();
    let text_allowed: HashSet<String> = [MODEL, TEXT, INSTRUCTION, DIMENSIONS]
        .into_iter()
        .map(String::from)
        .collect();
    for (label, body, required_image) in [
        ("imageBody", request.image_body.as_str(), true),
        ("textBody", request.text_body.as_str(), false),
    ] {
        let allowed = if required_image {
            &image_allowed
        } else {
            &text_allowed
        };
        let names = placeholders(body)?;
        for name in &names {
            if !allowed.contains(name) {
                return Err(format!("placeholderNotAllowedInBody:{label}:{name}"));
            }
        }
        if required_image
            && !(names.contains(IMAGE_BASE64)
                || names.contains(IMAGE_DATA_URL)
                || names.contains(IMAGE_MIME))
        {
            return Err("imagePlaceholderRequired".to_string());
        }
        if !required_image && !names.contains(TEXT) {
            return Err("textPlaceholderRequired".to_string());
        }
        check_raw_placeholders(body, &[DIMENSIONS])?;
        let values = sample_values(
            model,
            defaults.dim,
            defaults.query_instruction.as_str(),
            if required_image {
                defaults.doc_instruction.as_str()
            } else {
                defaults.query_instruction.as_str()
            },
            required_image,
        );
        let rendered = render_body(body, &values, allowed)?;
        serde_json::from_str::<Value>(&rendered).map_err(|_| format!("invalidJson:{label}"))?;
    }

    Ok(())
}

pub fn render_url(template: &str, model: &str) -> Result<String, String> {
    let allowed: HashSet<String> = [MODEL.to_string()].into_iter().collect();
    // Encode model before substituting into URL path / query.
    let encoded = encode_url_value(model);
    let values = vec![(MODEL.to_string(), encoded)];
    render_text(template, &values, false, &allowed)
}

pub fn render_header_value(
    template: &str,
    api_key: Option<&str>,
    model: &str,
) -> Result<String, String> {
    let allowed: HashSet<String> = [API_KEY.to_string(), MODEL.to_string()]
        .into_iter()
        .collect();
    let mut values = vec![(MODEL.to_string(), model.to_string())];
    if let Some(key) = api_key {
        values.push((API_KEY.to_string(), key.to_string()));
    }
    let rendered = render_text(template, &values, false, &allowed)?;
    if !header_safe(&rendered) {
        return Err("headerControlCharacter".to_string());
    }
    Ok(rendered)
}

pub struct HeaderRender<'a> {
    pub api_key: &'a str,
    pub model: &'a str,
}

pub fn render_headers(
    headers: &[HeaderTemplate],
    values: &HeaderRender<'_>,
) -> Result<Vec<(String, String)>, AppError> {
    let mut out = Vec::with_capacity(headers.len());
    for header in headers {
        let value = render_header_value(&header.value, Some(values.api_key), values.model)
            .map_err(|e| AppError::with_detail("invalidEmbeddingTemplate", e))?;
        out.push((header.name.clone(), value));
    }
    Ok(out)
}

#[derive(Clone, Debug)]
pub struct ImagePayload<'a> {
    pub base64: &'a str,
    pub mime: &'a str,
}

impl ImagePayload<'_> {
    fn data_url(&self) -> String {
        format!("data:{};base64,{}", self.mime, self.base64)
    }
}

pub fn render_embedding_image_body(
    request: &EmbeddingRequestTemplate,
    model: &str,
    dim: u32,
    instruction: &str,
    image: &ImagePayload<'_>,
) -> Result<String, AppError> {
    let dim_text = dim.to_string();
    let data_url = request
        .image_body
        .contains(IMAGE_DATA_URL)
        .then(|| image.data_url());
    let body = render_body_core(
        &request.image_body,
        |name| match name {
            MODEL => Some(model),
            IMAGE_BASE64 => Some(image.base64),
            IMAGE_DATA_URL => data_url.as_deref(),
            IMAGE_MIME => Some(image.mime),
            INSTRUCTION => Some(instruction),
            DIMENSIONS => Some(dim_text.as_str()),
            _ => None,
        },
        IMAGE_BODY_ALLOWED,
        None,
    )
    .map_err(|e| AppError::with_detail("invalidEmbeddingTemplate", e))?;
    Ok(body)
}

pub fn render_embedding_text_body(
    request: &EmbeddingRequestTemplate,
    model: &str,
    dim: u32,
    instruction: &str,
    text: &str,
) -> Result<String, AppError> {
    let dim_text = dim.to_string();
    let body = render_body_core(
        &request.text_body,
        |name| match name {
            MODEL => Some(model),
            TEXT => Some(text),
            INSTRUCTION => Some(instruction),
            DIMENSIONS => Some(dim_text.as_str()),
            _ => None,
        },
        TEXT_BODY_ALLOWED,
        None,
    )
    .map_err(|e| AppError::with_detail("invalidEmbeddingTemplate", e))?;
    Ok(body)
}

fn raw_placeholder(name: &str) -> bool {
    matches!(
        name,
        DIMENSIONS | DOCUMENTS | IMAGE_BASE64 | IMAGE_DATA_URL | IMAGE_MIME
    )
}

fn render_body_core<'a, F>(
    template: &str,
    lookup: F,
    allowed: &[&str],
    documents: Option<&[String]>,
) -> Result<String, String>
where
    F: Fn(&str) -> Option<&'a str>,
{
    let extra = documents.map_or(0, |docs| docs.iter().map(|d| d.len() + 1).sum());
    let mut out = String::with_capacity(template.len().saturating_add(extra));
    for token in tokenize(template)? {
        match token {
            Token::Literal(text) => out.push_str(&text),
            Token::Placeholder(name) => {
                if !allowed.contains(&name.as_str()) {
                    return Err(format!("placeholderNotAllowed:{name}"));
                }
                if name == DOCUMENTS {
                    if let Some(documents) = documents {
                        for (index, doc) in documents.iter().enumerate() {
                            if index > 0 {
                                out.push(',');
                            }
                            out.push_str(doc);
                        }
                        continue;
                    }
                }
                let Some(value) = lookup(&name) else {
                    return Err(format!("placeholderMissing:{name}"));
                };
                if raw_placeholder(&name) {
                    out.push_str(value);
                } else {
                    out.push_str(&json_escape(value));
                }
            }
        }
    }
    Ok(out)
}

fn render_body(
    template: &str,
    values: &[(String, String)],
    allowed: &HashSet<String>,
) -> Result<String, String> {
    let allowed: Vec<&str> = allowed.iter().map(String::as_str).collect();
    render_body_core(
        template,
        |name| {
            values
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.as_str())
        },
        &allowed,
        None,
    )
}

const IMAGE_BODY_ALLOWED: &[&str] = &[
    MODEL,
    IMAGE_BASE64,
    IMAGE_DATA_URL,
    IMAGE_MIME,
    INSTRUCTION,
    DIMENSIONS,
];
const TEXT_BODY_ALLOWED: &[&str] = &[MODEL, TEXT, INSTRUCTION, DIMENSIONS];
const DOCUMENT_ALLOWED: &[&str] = &[IMAGE_BASE64, IMAGE_DATA_URL, IMAGE_MIME];
const RERANK_BODY_ALLOWED: &[&str] = &[MODEL, QUERY, DOCUMENTS, INSTRUCTION];

fn sample_values(
    model: &str,
    dim: u32,
    query_instruction: &str,
    doc_instruction: &str,
    image: bool,
) -> Vec<(String, String)> {
    let b64 = "AA==";
    let mut values = vec![
        (MODEL.to_string(), model.to_string()),
        (TEXT.to_string(), "sample".to_string()),
        (
            INSTRUCTION.to_string(),
            if image {
                doc_instruction
            } else {
                query_instruction
            }
            .to_string(),
        ),
        (DIMENSIONS.to_string(), dim.to_string()),
    ];
    if image {
        values.push((IMAGE_BASE64.to_string(), b64.to_string()));
        values.push((
            IMAGE_DATA_URL.to_string(),
            format!("data:image/jpeg;base64,{b64}"),
        ));
        values.push((IMAGE_MIME.to_string(), "image/jpeg".to_string()));
    }
    values
}

// ---------- Rerank template validation (M3 foundation) ----------

impl RerankTemplate {
    pub fn validate(&self) -> Result<(), String> {
        if self.model.trim().is_empty() {
            return Err("modelRequired".to_string());
        }
        if !self.model.chars().all(|c| !c.is_control()) {
            return Err("modelInvalid".to_string());
        }
        if self.deployment_revision.trim().is_empty() {
            return Err("deploymentRevisionRequired".to_string());
        }
        if !(224..=2048).contains(&self.defaults.max_side) {
            return Err("invalidMaxSide".to_string());
        }
        if !matches!(self.defaults.format.as_str(), "jpeg" | "png" | "webp") {
            return Err("invalidImageFormat".to_string());
        }
        if !(60..=95).contains(&self.defaults.quality) {
            return Err("invalidQuality".to_string());
        }
        let url_names = placeholders(&self.request.url)?;
        if url_names.iter().any(|n| n != MODEL) {
            return Err("placeholderNotAllowedInUrl".to_string());
        }
        let sample_url = render_url(&self.request.url, &self.model)?;
        validate_url(&url::Url::parse(&sample_url).map_err(|_| "invalidUrl".to_string())?)?;

        let header_allowed: HashSet<String> = [API_KEY.to_string(), MODEL.to_string()]
            .into_iter()
            .collect();
        let mut auth = 0;
        for header in &self.request.headers {
            if header.name.contains('{') || !valid_header_name(&header.name) {
                return Err("invalidHeaderName".to_string());
            }
            let names = placeholders(&header.value)?;
            for name in &names {
                if !header_allowed.contains(name) {
                    return Err(format!("placeholderNotAllowedInHeader:{name}"));
                }
            }
            if names.contains(API_KEY) {
                auth += 1;
            }
            let sample = render_header_value(&header.value, Some("sample-key"), &self.model)?;
            if !header_safe(&sample) {
                return Err("headerControlCharacter".to_string());
            }
        }
        if auth != 1 {
            return Err("authHeaderRequired".to_string());
        }
        let body_allowed: HashSet<String> = [MODEL, QUERY, DOCUMENTS, INSTRUCTION]
            .into_iter()
            .map(String::from)
            .collect();
        let body_names = placeholders(&self.request.body)?;
        for name in &body_names {
            if !body_allowed.contains(name) {
                return Err(format!("placeholderNotAllowedInBody:body:{name}"));
            }
        }
        if !body_names.contains(DOCUMENTS) {
            return Err("documentsPlaceholderRequired".to_string());
        }
        check_raw_placeholders(&self.request.body, &[DOCUMENTS])?;
        let doc_names = placeholders(&self.request.document_template)?;
        let doc_allowed: HashSet<String> = [IMAGE_BASE64, IMAGE_DATA_URL, IMAGE_MIME]
            .into_iter()
            .map(String::from)
            .collect();
        for name in &doc_names {
            if !doc_allowed.contains(name) {
                return Err(format!("placeholderNotAllowedInDocument:{name}"));
            }
        }
        if !(doc_names.contains(IMAGE_BASE64)
            || doc_names.contains(IMAGE_DATA_URL)
            || doc_names.contains(IMAGE_MIME))
        {
            return Err("imagePlaceholderRequired".to_string());
        }
        let doc = render_document(
            &self.request.document_template,
            &ImagePayload {
                base64: "AA==",
                mime: "image/jpeg",
            },
        )
        .map_err(|e| e.code)?;
        serde_json::from_str::<Value>(&doc)
            .map_err(|_| "invalidJson:documentTemplate".to_string())?;
        let values = vec![
            (MODEL.to_string(), self.model.clone()),
            (QUERY.to_string(), "sample".to_string()),
            (INSTRUCTION.to_string(), self.defaults.instruction.clone()),
            (DOCUMENTS.to_string(), format!("{doc},{doc}")),
        ];
        let rendered = render_body(&self.request.body, &values, &body_allowed)?;
        serde_json::from_str::<Value>(&rendered).map_err(|_| "invalidJson:body".to_string())?;
        if !matches!(self.response.order.as_str(), "index" | "input") {
            return Err("invalidOrder".to_string());
        }
        if self.response.order == "index" && self.response.index_path.trim().is_empty() {
            return Err("invalidPath".to_string());
        }
        if !matches!(self.response.score_transform.as_str(), "none" | "sigmoid") {
            return Err("invalidScoreTransform".to_string());
        }
        validate_path(&self.response.list_path)?;
        validate_path(&self.response.score_path)?;
        validate_path(&self.response.index_path)?;
        Ok(())
    }
}

pub fn render_document(template: &str, image: &ImagePayload<'_>) -> Result<String, AppError> {
    let data_url = template.contains(IMAGE_DATA_URL).then(|| image.data_url());
    let doc = render_body_core(
        template,
        |name| match name {
            IMAGE_BASE64 => Some(image.base64),
            IMAGE_DATA_URL => data_url.as_deref(),
            IMAGE_MIME => Some(image.mime),
            _ => None,
        },
        DOCUMENT_ALLOWED,
        None,
    )
    .map_err(|e| AppError::with_detail("invalidEmbeddingTemplate", e))?;
    Ok(doc)
}

pub const MAX_RERANK_REQUEST_BYTES: usize = 16 * 1024 * 1024;

/// Render the rerank request body. `documents` are already rendered JSON
/// documents (see `render_document`); they are joined with `,` and inserted
/// as raw JSON. The total request size is bounded to keep uploads predictable.
pub fn render_rerank_body(
    template: &RerankTemplate,
    model: &str,
    instruction: &str,
    query: &str,
    documents: &[String],
) -> Result<String, AppError> {
    if documents.is_empty() {
        return Err(AppError::with_detail(
            "rerankInvalidResponse",
            "noCandidates",
        ));
    }
    let body = render_body_core(
        &template.request.body,
        |name| match name {
            MODEL => Some(model),
            QUERY => Some(query),
            INSTRUCTION => Some(instruction),
            _ => None,
        },
        RERANK_BODY_ALLOWED,
        Some(documents),
    )
    .map_err(|e| AppError::with_detail("invalidEmbeddingTemplate", e))?;
    if body.len() > MAX_RERANK_REQUEST_BYTES {
        return Err(AppError::new("rerankRequestTooLarge"));
    }
    Ok(body)
}

pub fn sigmoid(x: f32) -> f32 {
    if x >= 0.0 {
        1.0 / (1.0 + (-x).exp())
    } else {
        let e = x.exp();
        e / (1.0 + e)
    }
}

/// Parse rerank scores and map them back into the original candidate order.
/// `order: "index"` requires an index field covering every input candidate
/// exactly once; `order: "input"` maps returned order to input order.
pub fn extract_rerank_scores(
    response: &Value,
    template: &RerankResponseTemplate,
    expected: usize,
) -> Result<Vec<f32>, AppError> {
    if expected == 0 {
        return Err(AppError::new("rerankInvalidResponse"));
    }
    let invalid = || AppError::new("rerankInvalidResponse");
    let list = extract(response, &template.list_path).map_err(|_| invalid())?;
    let list = list.as_array().ok_or_else(invalid)?;
    if list.len() != expected {
        return Err(AppError::new("rerankInvalidResponse"));
    }
    let parse_score = |item: &Value| -> Result<f32, AppError> {
        let value = if template.score_path.is_empty() {
            item
        } else {
            extract(item, &template.score_path).map_err(|_| invalid())?
        };
        let number = value.as_f64().ok_or_else(invalid)?;
        if !number.is_finite() {
            return Err(invalid());
        }
        let mut score = number as f32;
        if !score.is_finite() {
            return Err(invalid());
        }
        if template.score_transform == "sigmoid" {
            score = sigmoid(score);
        }
        if !score.is_finite() {
            return Err(invalid());
        }
        Ok(score)
    };
    let mut scores = vec![0f32; expected];
    match template.order.as_str() {
        "index" => {
            let mut seen = vec![false; expected];
            for item in list {
                let index_value = extract(item, &template.index_path).map_err(|_| invalid())?;
                let index = index_value
                    .as_u64()
                    .or_else(|| {
                        let n = index_value.as_f64()?;
                        (n.is_finite() && n >= 0.0 && n.fract() == 0.0).then_some(n as u64)
                    })
                    .ok_or_else(invalid)? as usize;
                if index >= expected || seen[index] {
                    return Err(invalid());
                }
                seen[index] = true;
                scores[index] = parse_score(item)?;
            }
            if seen.iter().any(|v| !v) {
                return Err(invalid());
            }
        }
        "input" => {
            for (index, item) in list.iter().enumerate() {
                scores[index] = parse_score(item)?;
            }
        }
        _ => return Err(invalid()),
    }
    Ok(scores)
}

// ---------- Response path extraction ----------

#[derive(Debug, Clone, PartialEq)]
enum PathSegment {
    Key(String),
    Index(usize),
}

fn parse_path(path: &str) -> Result<Vec<PathSegment>, String> {
    if path.is_empty() {
        return Ok(Vec::new());
    }
    let bytes = path.as_bytes();
    let mut segments = Vec::new();
    let mut i = 0;
    let mut expect_key = true;
    while i < bytes.len() {
        match bytes[i] {
            b'.' => {
                if expect_key {
                    return Err("invalidPath".to_string());
                }
                expect_key = true;
                i += 1;
            }
            b'[' => {
                let start = i + 1;
                let mut end = start;
                while end < bytes.len() && bytes[end].is_ascii_digit() {
                    end += 1;
                }
                if end == start || bytes.get(end) != Some(&b']') {
                    return Err("invalidPath".to_string());
                }
                let index: usize = path[start..end]
                    .parse()
                    .map_err(|_| "invalidPath".to_string())?;
                segments.push(PathSegment::Index(index));
                i = end + 1;
                expect_key = false;
            }
            b => {
                if !(b.is_ascii_alphanumeric() || b == b'_') {
                    return Err("invalidPath".to_string());
                }
                if !expect_key {
                    return Err("invalidPath".to_string());
                }
                let start = i;
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                segments.push(PathSegment::Key(path[start..i].to_string()));
                expect_key = false;
            }
        }
    }
    if expect_key {
        return Err("invalidPath".to_string());
    }
    Ok(segments)
}

pub fn validate_path(path: &str) -> Result<(), String> {
    parse_path(path).map(|_| ())
}

pub fn extract<'a>(root: &'a Value, path: &str) -> Result<&'a Value, String> {
    let segments = parse_path(path)?;
    let mut current = root;
    for segment in segments {
        current = match segment {
            PathSegment::Key(key) => current.get(&key).ok_or_else(|| "pathMissing".to_string())?,
            PathSegment::Index(index) => current
                .as_array()
                .and_then(|array| array.get(index))
                .ok_or_else(|| "pathIndexOutOfRange".to_string())?,
        };
    }
    Ok(current)
}

pub fn extract_embedding(response: &Value, path: &str, dim: u32) -> Result<Vec<f32>, AppError> {
    let value = extract(response, path).map_err(|_| AppError::new("embeddingInvalidResponse"))?;
    let array = value
        .as_array()
        .ok_or_else(|| AppError::new("embeddingInvalidResponse"))?;
    if array.len() != dim as usize {
        return Err(AppError::with_detail(
            "embeddingDimMismatch",
            format!("expected {dim}, got {}", array.len()),
        ));
    }
    let mut vector = Vec::with_capacity(array.len());
    for item in array {
        let number = item
            .as_f64()
            .ok_or_else(|| AppError::new("embeddingInvalidResponse"))?;
        if !number.is_finite() {
            return Err(AppError::new("embeddingInvalidResponse"));
        }
        vector.push(number as f32);
    }
    if vector.iter().any(|v| !v.is_finite()) {
        return Err(AppError::new("embeddingInvalidResponse"));
    }
    Ok(vector)
}

pub fn l2_normalize(vector: &mut [f32]) -> Result<(), AppError> {
    let norm = vector.iter().map(|v| v * v).sum::<f32>().sqrt();
    if !norm.is_finite() || norm <= 1e-12 {
        return Err(AppError::new("embeddingInvalidResponse"));
    }
    for value in vector.iter_mut() {
        *value /= norm;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn allowed(names: &[&str]) -> HashSet<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    #[test]
    fn renders_single_pass_and_escapes_json() {
        let names = allowed(&[TEXT, API_KEY]);
        let values = vec![
            (
                TEXT.to_string(),
                "quote\" slash\\ newline\n\u{01} {api_key}".to_string(),
            ),
            (API_KEY.to_string(), "secret".to_string()),
        ];
        let rendered = render_text("{\"input\":\"{text}\"}", &values, true, &names).unwrap();
        assert_eq!(
            rendered,
            "{\"input\":\"quote\\\" slash\\\\ newline\\n\\u0001 {api_key}\"}"
        );
        let parsed: Value = serde_json::from_str(&rendered).unwrap();
        assert!(parsed["input"].as_str().unwrap().contains("{api_key}"));
        assert!(!rendered.contains("secret"));
    }

    #[test]
    fn literal_braces_and_json_object_braces_survive() {
        let names = allowed(&[MODEL]);
        let values = vec![(MODEL.to_string(), "m".to_string())];
        assert_eq!(
            render_text("{\"model\":\"{model}\"}", &values, false, &names).unwrap(),
            "{\"model\":\"m\"}"
        );
        assert_eq!(
            render_text("{{model}} {model}", &values, false, &names).unwrap(),
            "{model} m"
        );
        assert_eq!(
            render_text("{\"a\":{\"b\":1},\"m\":\"{model}\"}", &values, true, &names).unwrap(),
            "{\"a\":{\"b\":1},\"m\":\"m\"}"
        );
        assert_eq!(
            tokenize("{not valid}").unwrap(),
            vec![Token::Literal("{not valid}".into())]
        );
        assert_eq!(
            tokenize("{Model}").unwrap(),
            vec![Token::Literal("{Model}".into())]
        );
        assert_eq!(
            tokenize("{{x}}").unwrap(),
            vec![Token::Literal("{x}".into())]
        );
    }

    #[test]
    fn unknown_and_missing_placeholders_are_rejected() {
        let names = allowed(&[TEXT]);
        let values = vec![(TEXT.to_string(), "a".to_string())];
        assert_eq!(
            render_text("{nope}", &values, true, &names).unwrap_err(),
            "placeholderNotAllowed:nope"
        );
        assert_eq!(
            render_text("{model}", &values, true, &names).unwrap_err(),
            "placeholderNotAllowed:model"
        );
    }

    #[test]
    fn validates_scopes_headers_url_and_raw_placeholders() {
        let mut template = sample_template();
        validate_embedding_template(&template).unwrap();

        template.request.image_body = "{\"x\":\"{text}\"}".into();
        assert!(validate_embedding_template(&template)
            .unwrap_err()
            .contains("NotAllowed"));

        let mut template = sample_template();
        template.request.text_body = "{\"x\":\"{dimensions}\",\"t\":\"{text}\"}".into();
        assert_eq!(
            validate_embedding_template(&template).unwrap_err(),
            "rawPlaceholderInString:dimensions"
        );

        let mut template = sample_template();
        template.request.url = "http://example.com/v1".into();
        assert_eq!(
            validate_embedding_template(&template).unwrap_err(),
            "endpointForbidden"
        );

        let mut template = sample_template();
        template.request.url = "https://user:pass@example.com/v1".into();
        assert_eq!(
            validate_embedding_template(&template).unwrap_err(),
            "urlUserInfo"
        );

        let mut template = sample_template();
        template.request.url = "https://example.com/{api_key}".into();
        assert_eq!(
            validate_embedding_template(&template).unwrap_err(),
            "placeholderNotAllowedInUrl:api_key"
        );

        let mut template = sample_template();
        template.request.headers[0].value = "Bearer {api_key}\r\nX: y".into();
        assert_eq!(
            validate_embedding_template(&template).unwrap_err(),
            "headerControlCharacter"
        );

        let mut template = sample_template();
        template.request.headers[0].name = "Bad Header".into();
        assert_eq!(
            validate_embedding_template(&template).unwrap_err(),
            "invalidHeaderName"
        );

        let mut template = sample_template();
        template.request.headers.push(HeaderTemplate {
            name: "X-Key".into(),
            value: "{api_key}".into(),
        });
        assert_eq!(
            validate_embedding_template(&template).unwrap_err(),
            "multipleAuthHeaders"
        );
    }

    #[test]
    fn renders_raw_dimensions_and_documents() {
        let request = EmbeddingRequestTemplate {
            url: "https://example.com/v1".into(),
            headers: vec![],
            image_body: "{\"dim\":{dimensions},\"img\":\"{image_data_url}\"}".into(),
            text_body: "{\"dim\":{dimensions},\"text\":\"{text}\"}".into(),
        };
        let body = render_embedding_image_body(
            &request,
            "m",
            2048,
            "doc",
            &ImagePayload {
                base64: "AA==",
                mime: "image/jpeg",
            },
        )
        .unwrap();
        assert_eq!(
            body,
            "{\"dim\":2048,\"img\":\"data:image/jpeg;base64,AA==\"}"
        );
    }

    #[test]
    fn extracts_paths_and_validates_embedding() {
        let value = json!({"data": [{"embedding": [1.0, 2.0]}], "root": 3});
        assert_eq!(
            extract(&value, "data[0].embedding").unwrap(),
            &json!([1.0, 2.0])
        );
        assert_eq!(extract(&value, "").unwrap(), &value);
        assert!(extract(&value, "data[1].embedding").is_err());
        assert!(extract(&value, "data[-1]").is_err());
        assert!(extract(&value, "data..embedding").is_err());
        assert!(extract(&value, "data[x]").is_err());
        assert!(extract(&value, "missing").is_err());
        assert_eq!(
            extract_embedding(&value, "data[0].embedding", 2).unwrap(),
            vec![1.0, 2.0]
        );
        assert_eq!(
            extract_embedding(&value, "data[0].embedding", 3)
                .unwrap_err()
                .code,
            "embeddingDimMismatch"
        );
        assert_eq!(
            extract_embedding(&value, "root", 1).unwrap_err().code,
            "embeddingInvalidResponse"
        );
        let mut vector = vec![3.0, 4.0];
        l2_normalize(&mut vector).unwrap();
        assert!((vector[0] - 0.6).abs() < 1e-6);
        assert!((vector[1] - 0.8).abs() < 1e-6);
        assert!(l2_normalize(&mut [0.0, 0.0]).is_err());
        assert!((sigmoid(0.0) - 0.5).abs() < 1e-6);
        assert!(sigmoid(1000.0) == 1.0);
        assert!(sigmoid(-1000.0) >= 0.0);
    }

    fn sample_rerank_template() -> RerankTemplate {
        RerankTemplate {
            schema_version: 1,
            id: "rerank-test".into(),
            name: "Rerank Test".into(),
            model: "rerank-model".into(),
            deployment_revision: "rev-1".into(),
            defaults: RerankDefaults::default(),
            request: RerankRequestTemplate {
                url: "https://example.com/v1/rerank".into(),
                headers: vec![
                    HeaderTemplate {
                        name: "Authorization".into(),
                        value: "Bearer {api_key}".into(),
                    },
                    HeaderTemplate {
                        name: "Content-Type".into(),
                        value: "application/json".into(),
                    },
                ],
                body: "{\"model\":\"{model}\",\"query\":\"{query}\",\"documents\":[{documents}],\"instruction\":\"{instruction}\"}".into(),
                document_template: "{\"image\":\"{image_data_url}\"}".into(),
            },
            response: RerankResponseTemplate {
                list_path: "results".into(),
                score_path: "relevance_score".into(),
                index_path: "index".into(),
                order: "index".into(),
                score_transform: "none".into(),
            },
            docs_url: None,
            verified_at: None,
            endpoint_verified_at: None,
            quality_verified_at: None,
            verification_summary: None,
        }
    }

    #[test]
    fn rerank_template_validates_and_renders_raw_documents_safely() {
        let template = sample_rerank_template();
        template.validate().unwrap();
        let doc = render_document(
            &template.request.document_template,
            &ImagePayload {
                base64: "AA==",
                mime: "image/jpeg",
            },
        )
        .unwrap();
        assert_eq!(doc, "{\"image\":\"data:image/jpeg;base64,AA==\"}");
        let body = render_rerank_body(
            &template,
            "m",
            "rank it",
            "quote\" {api_key} {model}",
            &[doc.clone(), doc],
        )
        .unwrap();
        let parsed: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(parsed["documents"].as_array().unwrap().len(), 2);
        assert_eq!(
            parsed["query"].as_str().unwrap(),
            "quote\" {api_key} {model}"
        );
        assert_eq!(parsed["instruction"], "rank it");

        let mut bad = sample_rerank_template();
        bad.request.body = "{\"documents\":\"{documents}\"}".into();
        assert_eq!(
            bad.validate().unwrap_err(),
            "rawPlaceholderInString:documents"
        );

        let mut bad = sample_rerank_template();
        bad.request.body = "{\"query\":\"{text}\"}".into();
        assert!(bad.validate().unwrap_err().contains("NotAllowed"));

        let mut bad = sample_rerank_template();
        bad.request.document_template = "{\"text\":\"no image\"}".into();
        assert_eq!(bad.validate().unwrap_err(), "imagePlaceholderRequired");

        let mut bad = sample_rerank_template();
        bad.request.body = "{\"documents\":[{documents}],\"q\":\"{query}\"}".into();
        bad.response.order = "unknown".into();
        assert_eq!(bad.validate().unwrap_err(), "invalidOrder");
        bad.response.order = "index".into();
        bad.response.score_transform = "log".into();
        assert_eq!(bad.validate().unwrap_err(), "invalidScoreTransform");

        let mut auth = sample_rerank_template();
        auth.request.headers[0].value = "Token".into();
        assert_eq!(auth.validate().unwrap_err(), "authHeaderRequired");
    }

    #[test]
    fn rerank_response_maps_index_and_input_order_with_transforms() {
        let template = sample_rerank_template();
        let index_response = json!({
            "results": [
                {"index": 1, "relevance_score": 0.2},
                {"index": 0, "relevance_score": 0.9}
            ]
        });
        assert_eq!(
            extract_rerank_scores(&index_response, &template.response, 2).unwrap(),
            vec![0.9, 0.2]
        );

        let duplicate = json!({
            "results": [
                {"index": 0, "relevance_score": 0.2},
                {"index": 0, "relevance_score": 0.9}
            ]
        });
        assert_eq!(
            extract_rerank_scores(&duplicate, &template.response, 2)
                .unwrap_err()
                .code,
            "rerankInvalidResponse"
        );
        let missing = json!({"results": [{"index": 0, "relevance_score": 0.2}]});
        assert!(extract_rerank_scores(&missing, &template.response, 2).is_err());
        let out_of_range = json!({"results": [{"index": 0, "relevance_score": 0.2}, {"index": 2, "relevance_score": 0.9}]});
        assert!(extract_rerank_scores(&out_of_range, &template.response, 2).is_err());
        let nan_score = json!({"results": [{"index": 0, "relevance_score": "x"}, {"index": 1, "relevance_score": 0.2}]});
        assert!(extract_rerank_scores(&nan_score, &template.response, 2).is_err());

        let mut input_response = template.response.clone();
        input_response.order = "input".into();
        input_response.score_path = String::new();
        input_response.index_path = String::new();
        input_response.score_transform = "sigmoid".into();
        let scores = extract_rerank_scores(
            &json!({"results": [0.0, -1000.0, 1000.0]}),
            &input_response,
            3,
        )
        .unwrap();
        assert!((scores[0] - 0.5).abs() < 1e-6);
        assert_eq!(scores[1], 0.0);
        assert_eq!(scores[2], 1.0);

        let wrong_len = json!({"results": [0.0, 1.0]});
        assert!(extract_rerank_scores(&wrong_len, &input_response, 3).is_err());

        // Request size is bounded before sending.
        let huge_doc = "x".repeat(MAX_RERANK_REQUEST_BYTES + 1);
        let body = render_rerank_body(&template, "m", "", "q", &[huge_doc]);
        assert_eq!(body.unwrap_err().code, "rerankRequestTooLarge");
    }

    fn sample_template() -> EmbeddingTemplate {
        EmbeddingTemplate {
            schema_version: 1,
            id: "test".into(),
            name: "Test".into(),
            modalities: vec!["text".into(), "image".into()],
            model: "test-model".into(),
            deployment_revision: "rev-1".into(),
            defaults: EmbeddingDefaults {
                dim: 2,
                query_instruction: "q".into(),
                doc_instruction: "d".into(),
                max_side: 768,
                format: "jpeg".into(),
                quality: 85,
            },
            request: EmbeddingRequestTemplate {
                url: "https://example.com/v1".into(),
                headers: vec![
                    HeaderTemplate {
                        name: "Authorization".into(),
                        value: "Bearer {api_key}".into(),
                    },
                    HeaderTemplate {
                        name: "Content-Type".into(),
                        value: "application/json".into(),
                    },
                ],
                image_body: "{\"model\":\"{model}\",\"input\":{\"image\":\"{image_data_url}\"},\"dimensions\":{dimensions}}".into(),
                text_body: "{\"model\":\"{model}\",\"input\":\"{text}\",\"dimensions\":{dimensions}}".into(),
            },
            response: EmbeddingResponseTemplate {
                embedding_path: "data[0].embedding".into(),
            },
            docs_url: None,
            verified_at: None,
            endpoint_verified_at: None,
            quality_verified_at: None,
            verification_summary: None,
            threshold_calibration: None,
        }
    }
}

use std::fs;
use std::time::UNIX_EPOCH;

use percent_encoding::percent_decode_str;
use tauri::http::{header, Method, Request, Response, StatusCode};
use tauri::{AppHandle, Manager, UriSchemeContext, UriSchemeResponder, Wry};

use crate::cache::db::{rel_to_os_path, thumb_path};
use crate::state::AppState;

const MAX_REL_DEPTH: usize = 64;

/// 自定义协议 `imagin://` 的异步入口（Windows/Android 下实际为 `http://imagin.localhost/`）。
/// URL 形式：`/<rootId>/<thumb|orig>/<percent-encoded rel path>?v=<mtime>`
pub fn handle(
    ctx: UriSchemeContext<'_, Wry>,
    request: Request<Vec<u8>>,
    responder: UriSchemeResponder,
) {
    let app = ctx.app_handle().clone();
    tauri::async_runtime::spawn(async move {
        let response = serve(&app, &request).await;
        responder.respond(response);
    });
}

async fn serve(app: &AppHandle, request: &Request<Vec<u8>>) -> Response<Vec<u8>> {
    let raw_path = request.uri().path();
    let Some((root_id, kind, rel)) = parse_path(raw_path) else {
        return text_response(StatusCode::BAD_REQUEST, "bad request");
    };

    let root = match app.state::<AppState>().root_path(root_id) {
        Some(path) => path,
        None => return text_response(StatusCode::NOT_FOUND, "root not found"),
    };

    let is_thumb = kind == "thumb";
    let target = if is_thumb {
        thumb_path(&root, &rel)
    } else {
        root.join(rel_to_os_path(&rel))
    };

    // 规范化后再确认目标仍在允许的目录内，防止符号链接/路径逃逸。
    let Ok(canonical) = dunce::canonicalize(&target) else {
        return text_response(StatusCode::NOT_FOUND, "not found");
    };
    let allowed = if is_thumb {
        let thumbs_dir = root
            .join(crate::cache::db::CACHE_DIR_NAME)
            .join(crate::cache::db::THUMBS_DIR_NAME);
        match dunce::canonicalize(&thumbs_dir) {
            Ok(dir) => canonical.starts_with(&dir),
            Err(_) => false,
        }
    } else {
        canonical.starts_with(&root)
    };
    if !allowed {
        return text_response(StatusCode::FORBIDDEN, "forbidden");
    }

    let (mime, cache_control) = if is_thumb {
        ("image/webp", "public, max-age=31536000, immutable")
    } else {
        (mime_for(&rel), "no-cache")
    };

    let if_none_match = request
        .headers()
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let is_head = request.method() == Method::HEAD;

    let file_path = canonical.clone();
    let read_result = tauri::async_runtime::spawn_blocking(move || -> std::io::Result<FileRead> {
        let meta = fs::metadata(&file_path)?;
        let etag = make_etag(&meta);
        let file_len = meta.len();
        if if_none_match
            .as_deref()
            .is_some_and(|value| etag_matches(value, &etag))
        {
            return Ok(FileRead {
                bytes: Vec::new(),
                etag,
                file_len,
                not_modified: true,
            });
        }
        let bytes = if is_head {
            Vec::new()
        } else {
            fs::read(&file_path)?
        };
        Ok(FileRead {
            bytes,
            etag,
            file_len,
            not_modified: false,
        })
    })
    .await;

    let read = match read_result {
        Ok(Ok(read)) => read,
        Ok(Err(_)) => return text_response(StatusCode::NOT_FOUND, "not found"),
        Err(_) => return text_response(StatusCode::INTERNAL_SERVER_ERROR, "read failed"),
    };

    if read.not_modified {
        let mut builder = Response::builder()
            .status(StatusCode::NOT_MODIFIED)
            .header(header::ETAG, &read.etag)
            .header(header::CACHE_CONTROL, cache_control);
        if cache_control.contains("immutable") {
            builder = builder.header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*");
        }
        return builder.body(Vec::new()).unwrap_or_else(|_| {
            text_response(StatusCode::INTERNAL_SERVER_ERROR, "response error")
        });
    }

    // HEAD 不读取文件内容，Content-Length 必须来自文件元数据。
    let content_length = if is_head {
        read.file_len
    } else {
        read.bytes.len() as u64
    };
    let mut builder = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime)
        .header(header::CONTENT_LENGTH, content_length.to_string())
        .header(header::CACHE_CONTROL, cache_control)
        .header(header::ETAG, &read.etag)
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*");
    if is_head {
        builder = builder.header(header::ACCEPT_RANGES, "none");
        return builder.body(Vec::new()).unwrap_or_else(|_| {
            text_response(StatusCode::INTERNAL_SERVER_ERROR, "response error")
        });
    }
    builder
        .body(read.bytes)
        .unwrap_or_else(|_| text_response(StatusCode::INTERNAL_SERVER_ERROR, "response error"))
}

struct FileRead {
    bytes: Vec<u8>,
    etag: String,
    file_len: u64,
    not_modified: bool,
}

fn make_etag(meta: &fs::Metadata) -> String {
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("\"{:x}-{:x}\"", modified, meta.len())
}

fn etag_matches(header_value: &str, etag: &str) -> bool {
    header_value.split(',').any(|part| {
        let part = part.trim();
        part == etag || part.strip_prefix("W/") == Some(etag)
    })
}

fn parse_path(raw: &str) -> Option<(i64, &str, String)> {
    let trimmed = raw.trim_start_matches('/');
    let mut parts = trimmed.splitn(3, '/');
    let root_id: i64 = parts.next()?.parse().ok()?;
    let kind = parts.next()?;
    if kind != "thumb" && kind != "orig" {
        return None;
    }
    let rest = parts.next()?;
    if rest.is_empty() {
        return None;
    }

    let mut segments: Vec<String> = Vec::new();
    for seg in rest.split('/') {
        if seg.is_empty() {
            return None;
        }
        let decoded = percent_decode_str(seg).decode_utf8().ok()?;
        if decoded.is_empty() || decoded == "." || decoded == ".." {
            return None;
        }
        if decoded.contains('/') || decoded.contains('\\') || decoded.contains('\0') {
            return None;
        }
        if cfg!(windows) && decoded.contains(':') {
            return None;
        }
        if segments.len() >= MAX_REL_DEPTH {
            return None;
        }
        segments.push(decoded.into_owned());
    }
    Some((root_id, kind, segments.join("/")))
}

fn mime_for(rel: &str) -> &'static str {
    let ext = rel
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "tif" | "tiff" => "image/tiff",
        "avif" => "image/avif",
        "tga" => "image/x-tga",
        "qoi" => "image/qoi",
        "hdr" => "image/vnd.radiance",
        "dds" => "image/vnd-ms.dds",
        "pnm" | "pbm" | "pgm" | "ppm" | "pam" => "image/x-portable-anymap",
        "svg" => "image/svg+xml",
        _ => "application/octet-stream",
    }
}

fn text_response(status: StatusCode, message: &str) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .body(message.as_bytes().to_vec())
        .unwrap_or_else(|_| Response::new(Vec::new()))
}

#[cfg(test)]
mod tests {
    use super::parse_path;

    #[test]
    fn parses_valid_image_path() {
        let (root_id, kind, rel) = parse_path("/42/thumb/%E9%A3%8E%E6%99%AF/a%20b.png").unwrap();
        assert_eq!(root_id, 42);
        assert_eq!(kind, "thumb");
        assert_eq!(rel, "风景/a b.png");
    }

    #[test]
    fn decodes_special_characters() {
        let (_, kind, rel) =
            parse_path("/1/orig/sub/a%20b%20%231%20%28test%29%20%26%20more.jpg").unwrap();
        assert_eq!(kind, "orig");
        assert_eq!(rel, "sub/a b #1 (test) & more.jpg");
    }

    #[test]
    fn rejects_malformed_or_traversal_paths() {
        assert!(parse_path("/1/bad/a.png").is_none());
        assert!(parse_path("/abc/orig/a.png").is_none());
        assert!(parse_path("/1/orig/").is_none());
        assert!(parse_path("/1/orig/%2e%2e/secret.txt").is_none());
        assert!(parse_path("/1/orig/a/..").is_none());
        assert!(parse_path("/1/orig/a%2Fb.png").is_none());
        assert!(parse_path("/1/orig/a%5Cb.png").is_none());
        assert!(parse_path("/1/orig/a%00b.png").is_none());
    }
}

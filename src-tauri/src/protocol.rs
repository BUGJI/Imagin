use std::fs;
use std::io::Read;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};

use percent_encoding::percent_decode_str;
use tauri::http::{header, Method, Request, Response, StatusCode};
use tauri::{AppHandle, Manager, UriSchemeContext, UriSchemeResponder, Wry};

use crate::cache::db::{rel_to_os_path, thumb_path};
use crate::cache::thumb::image_format_of;
use crate::state::AppState;

const MAX_REL_DEPTH: usize = 64;
/// 自定义协议响应在内存中缓冲的单文件上限（Tauri 协议 API 要求完整响应体）。
const MAX_RESPONSE_BYTES: u64 = 256 * 1024 * 1024;
/// 缩略图响应：体积小、数量多，不应与灯箱原图共用低并发额度。
/// WebView 同源连接数通常为 6，留出余量避免后端额度成为瓶颈。
const MAX_IN_FLIGHT_THUMB_RESPONSES: usize = 16;
const MAX_IN_FLIGHT_THUMB_RESPONSE_BYTES: u64 = 128 * 1024 * 1024;
/// 原图响应：数量与总字节双重限制，避免并发大图把内存翻倍。
/// 数量至少覆盖「当前图 + 前后各 2 张预载」的 5 个并发请求，避免当前图排在预载后面等待。
const MAX_IN_FLIGHT_ORIG_RESPONSES: usize = 6;
const MAX_IN_FLIGHT_ORIG_RESPONSE_BYTES: u64 = 512 * 1024 * 1024;
/// 等待响应预算的最长时间，超时返回 503。
const RESPONSE_BUDGET_TIMEOUT: Duration = Duration::from_secs(30);
/// 缩略图版本为 updated_at；原图版本为 mtime（含毫秒内余数）+ size。
/// 版本变化时 URL 随之变化，同一 URL 的内容永不改变，可长期不可变缓存。
const IMMUTABLE_CACHE_CONTROL: &str = "public, max-age=31536000, immutable";

struct BudgetState {
    in_flight: usize,
    reserved_bytes: u64,
}

struct ResponseBudget {
    max_in_flight: usize,
    max_bytes: u64,
    timeout: Duration,
    state: Mutex<BudgetState>,
    released: Condvar,
}

impl ResponseBudget {
    const fn new(max_in_flight: usize, max_bytes: u64, timeout: Duration) -> Self {
        Self {
            max_in_flight,
            max_bytes,
            timeout,
            state: Mutex::new(BudgetState {
                in_flight: 0,
                reserved_bytes: 0,
            }),
            released: Condvar::new(),
        }
    }

    fn acquire(&'static self, bytes: u64) -> Option<ResponsePermit> {
        let bytes = bytes.max(1);
        if bytes > self.max_bytes {
            return None;
        }
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let deadline = Instant::now() + self.timeout;
        loop {
            if state.in_flight < self.max_in_flight
                && state.reserved_bytes.saturating_add(bytes) <= self.max_bytes
            {
                state.in_flight += 1;
                state.reserved_bytes = state.reserved_bytes.saturating_add(bytes);
                return Some(ResponsePermit {
                    budget: self,
                    bytes,
                });
            }
            let now = Instant::now();
            if now >= deadline {
                return None;
            }
            let (guard, _) = self
                .released
                .wait_timeout(state, deadline - now)
                .unwrap_or_else(|e| e.into_inner());
            state = guard;
        }
    }
}

struct ResponsePermit {
    budget: &'static ResponseBudget,
    bytes: u64,
}

impl Drop for ResponsePermit {
    fn drop(&mut self) {
        let mut state = self.budget.state.lock().unwrap_or_else(|e| e.into_inner());
        state.in_flight = state.in_flight.saturating_sub(1);
        state.reserved_bytes = state.reserved_bytes.saturating_sub(self.bytes);
        drop(state);
        self.budget.released.notify_all();
    }
}

static THUMB_RESPONSE_BUDGET: ResponseBudget = ResponseBudget::new(
    MAX_IN_FLIGHT_THUMB_RESPONSES,
    MAX_IN_FLIGHT_THUMB_RESPONSE_BYTES,
    RESPONSE_BUDGET_TIMEOUT,
);
static ORIG_RESPONSE_BUDGET: ResponseBudget = ResponseBudget::new(
    MAX_IN_FLIGHT_ORIG_RESPONSES,
    MAX_IN_FLIGHT_ORIG_RESPONSE_BYTES,
    RESPONSE_BUDGET_TIMEOUT,
);

/// 自定义协议 `imagin://` 的异步入口（Windows/Android 下实际为 `http://imagin.localhost/`）。
/// URL 形式：`/<rootId>/<thumb|orig>/<percent-encoded rel path>?v=<version>`
pub fn handle(
    ctx: UriSchemeContext<'_, Wry>,
    request: Request<Vec<u8>>,
    responder: UriSchemeResponder,
) {
    let app = ctx.app_handle().clone();
    tauri::async_runtime::spawn(async move {
        let (response, permit) = serve(&app, &request).await;
        responder.respond(response);
        // 持有响应预算许可直到响应交给 WebView，限制并发缓冲峰值。
        drop(permit);
    });
}

async fn serve(
    app: &AppHandle,
    request: &Request<Vec<u8>>,
) -> (Response<Vec<u8>>, Option<ResponsePermit>) {
    let method = request.method();
    if method != Method::GET && method != Method::HEAD {
        return (
            text_response(StatusCode::METHOD_NOT_ALLOWED, "method not allowed"),
            None,
        );
    }

    let raw_path = request.uri().path();
    let Some((root_id, kind, rel)) = parse_path(raw_path) else {
        return (text_response(StatusCode::BAD_REQUEST, "bad request"), None);
    };

    let root = match app.state::<AppState>().root_path(root_id) {
        Some(path) => path,
        None => return (text_response(StatusCode::NOT_FOUND, "root not found"), None),
    };

    // 仅允许已支持并与图片相关的扩展名；真正的访问范围还会由索引记录进一步收紧。
    if !is_allowed_image_rel(&rel) {
        return (text_response(StatusCode::FORBIDDEN, "forbidden"), None);
    }

    let is_thumb = kind == "thumb";
    let target = if is_thumb {
        thumb_path(&root, &rel)
    } else {
        root.join(rel_to_os_path(&rel))
    };

    // 原图 URL 带 mtime+size 版本：扫描更新索引后版本变化，WebView 可直接复用缓存，
    // 不再像 no-cache 那样在预载/回访时反复发起 304 校验；仍保留 ETag/If-None-Match 兼容。
    let (mime, cache_control) = if is_thumb {
        ("image/webp", IMMUTABLE_CACHE_CONTROL)
    } else {
        match mime_for(&rel) {
            Some(mime) => (mime, IMMUTABLE_CACHE_CONTROL),
            None => return (text_response(StatusCode::FORBIDDEN, "forbidden"), None),
        }
    };

    let if_none_match = request
        .headers()
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let is_head = method == Method::HEAD;

    let root_for_check = root.clone();
    let app_for_check = app.clone();
    let read_result = tauri::async_runtime::spawn_blocking(move || -> ReadOutcome {
        let state = app_for_check.state::<AppState>();
        // 规范化后再确认目标仍在允许的目录内，防止符号链接/路径逃逸。
        let Ok(canonical) = dunce::canonicalize(&target) else {
            return ReadOutcome::NotFound;
        };
        let allowed_root = if is_thumb {
            match state.canonical_thumbs_dir(root_id) {
                Some(path) => path,
                None => return ReadOutcome::NotFound,
            }
        } else {
            // state 中保存的根目录路径在注册时已规范化，无需逐请求重复 canonicalize。
            root_for_check
        };
        if !canonical.starts_with(&allowed_root) {
            return ReadOutcome::Forbidden;
        }
        // 原图/缩略图都必须对应缓存索引中的图片记录，不能读取根目录内任意文件。
        if !state.is_image_indexed(root_id, &rel) {
            return ReadOutcome::Forbidden;
        }
        let meta = match fs::metadata(&canonical) {
            Ok(meta) if meta.is_file() => meta,
            Ok(_) => return ReadOutcome::Forbidden,
            Err(_) => return ReadOutcome::NotFound,
        };
        let etag = make_etag(&meta);
        let file_len = meta.len();
        if if_none_match
            .as_deref()
            .is_some_and(|value| etag_matches(value, &etag))
        {
            return ReadOutcome::File(FileRead {
                bytes: Vec::new(),
                etag,
                file_len,
                not_modified: true,
                permit: None,
            });
        }
        if is_head {
            return ReadOutcome::File(FileRead {
                bytes: Vec::new(),
                etag,
                file_len,
                not_modified: false,
                permit: None,
            });
        }
        if file_len > MAX_RESPONSE_BYTES {
            return ReadOutcome::TooLarge;
        }
        let budget = if is_thumb {
            &THUMB_RESPONSE_BUDGET
        } else {
            &ORIG_RESPONSE_BUDGET
        };
        let Some(permit) = budget.acquire(file_len) else {
            return ReadOutcome::Busy;
        };
        match read_bounded(&canonical, file_len, MAX_RESPONSE_BYTES) {
            Ok(bytes) => ReadOutcome::File(FileRead {
                bytes,
                etag,
                file_len,
                not_modified: false,
                permit: Some(permit),
            }),
            Err(BoundedReadError::TooLarge) => ReadOutcome::TooLarge,
            Err(BoundedReadError::Io) => ReadOutcome::Failed,
        }
    })
    .await;

    let outcome = match read_result {
        Ok(outcome) => outcome,
        Err(_) => {
            return (
                text_response(StatusCode::INTERNAL_SERVER_ERROR, "read failed"),
                None,
            )
        }
    };

    let read = match outcome {
        ReadOutcome::File(read) => read,
        ReadOutcome::NotFound => return (text_response(StatusCode::NOT_FOUND, "not found"), None),
        ReadOutcome::Forbidden => return (text_response(StatusCode::FORBIDDEN, "forbidden"), None),
        ReadOutcome::TooLarge => {
            return (
                text_response(StatusCode::PAYLOAD_TOO_LARGE, "file too large"),
                None,
            )
        }
        ReadOutcome::Busy => {
            return (
                text_response(StatusCode::SERVICE_UNAVAILABLE, "server busy"),
                None,
            )
        }
        ReadOutcome::Failed => {
            return (
                text_response(StatusCode::INTERNAL_SERVER_ERROR, "read failed"),
                None,
            )
        }
    };

    let FileRead {
        bytes,
        etag,
        file_len,
        not_modified,
        permit,
    } = read;

    // 本应用只通过 <img> 消费该协议，不需要跨源脚本读取；不返回通配
    // Access-Control-Allow-Origin，避免其他来源的页面读取响应内容。
    if not_modified {
        let builder = Response::builder()
            .status(StatusCode::NOT_MODIFIED)
            .header(header::ETAG, &etag)
            .header(header::CACHE_CONTROL, cache_control);
        let response = builder
            .body(Vec::new())
            .unwrap_or_else(|_| text_response(StatusCode::INTERNAL_SERVER_ERROR, "response error"));
        return (response, permit);
    }

    // HEAD 不读取文件内容，Content-Length 必须来自文件元数据。
    let content_length = if is_head {
        file_len
    } else {
        bytes.len() as u64
    };
    let mut builder = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime)
        .header(header::CONTENT_LENGTH, content_length.to_string())
        .header(header::CACHE_CONTROL, cache_control)
        .header(header::ETAG, &etag);
    if is_head {
        builder = builder.header(header::ACCEPT_RANGES, "none");
        let response = builder
            .body(Vec::new())
            .unwrap_or_else(|_| text_response(StatusCode::INTERNAL_SERVER_ERROR, "response error"));
        return (response, permit);
    }
    let response = builder
        .body(bytes)
        .unwrap_or_else(|_| text_response(StatusCode::INTERNAL_SERVER_ERROR, "response error"));
    (response, permit)
}

enum ReadOutcome {
    File(FileRead),
    NotFound,
    Forbidden,
    TooLarge,
    Busy,
    Failed,
}

#[derive(Debug)]
enum BoundedReadError {
    TooLarge,
    Io,
}

fn read_bounded(
    path: &std::path::Path,
    expected_len: u64,
    max_bytes: u64,
) -> Result<Vec<u8>, BoundedReadError> {
    let file = fs::File::open(path).map_err(|_| BoundedReadError::Io)?;
    // 按元数据声明的长度一次性分配，避免大图 read_to_end 时多次扩容拷贝。
    let mut bytes = Vec::with_capacity(expected_len.min(max_bytes) as usize);
    file.take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|_| BoundedReadError::Io)?;
    if bytes.len() as u64 > max_bytes {
        return Err(BoundedReadError::TooLarge);
    }
    Ok(bytes)
}

struct FileRead {
    bytes: Vec<u8>,
    etag: String,
    file_len: u64,
    not_modified: bool,
    permit: Option<ResponsePermit>,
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

fn is_allowed_image_rel(rel: &str) -> bool {
    let ext = rel
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default();
    image_format_of(&ext).is_some()
}

fn mime_for(rel: &str) -> Option<&'static str> {
    let ext = rel
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        "bmp" => Some("image/bmp"),
        "ico" => Some("image/x-icon"),
        "tif" | "tiff" => Some("image/tiff"),
        "avif" => Some("image/avif"),
        "tga" => Some("image/x-tga"),
        "qoi" => Some("image/qoi"),
        "hdr" => Some("image/vnd.radiance"),
        "dds" => Some("image/vnd-ms.dds"),
        "pnm" | "pbm" | "pgm" | "ppm" | "pam" => Some("image/x-portable-anymap"),
        "svg" => Some("image/svg+xml"),
        _ => None,
    }
}

fn text_response(status: StatusCode, message: &str) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(message.as_bytes().to_vec())
        .unwrap_or_else(|_| Response::new(Vec::new()))
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn allowlist_accepts_images_and_rejects_other_files() {
        for rel in ["a.png", "dir/photo.JPG", "x.tiff", "a.qoi", "b.webp"] {
            assert!(is_allowed_image_rel(rel), "{rel} should be allowed");
            assert!(mime_for(rel).is_some_and(|m| m.starts_with("image/")));
        }
        for rel in [
            "notes.txt",
            "secret.json",
            "a.html",
            "run.exe",
            "noext",
            "a.svg",
        ] {
            assert!(!is_allowed_image_rel(rel), "{rel} should be rejected");
        }
    }

    #[test]
    fn bounded_read_rejects_files_over_limit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.bin");
        fs::write(&path, b"123456789").unwrap();
        assert_eq!(read_bounded(&path, 9, 9).unwrap(), b"123456789");
        assert!(matches!(
            read_bounded(&path, 9, 8),
            Err(BoundedReadError::TooLarge)
        ));
    }

    #[test]
    fn response_budget_limits_count_bytes_and_releases() {
        let budget: &'static ResponseBudget = Box::leak(Box::new(ResponseBudget::new(
            2,
            100,
            Duration::from_millis(30),
        )));
        let first = budget.acquire(60).unwrap();
        assert!(budget.acquire(60).is_none()); // 60 + 60 > 100，等待超时
        let second = budget.acquire(40).unwrap();
        assert!(budget.acquire(1).is_none()); // 并发数量已达上限
        drop(first);
        let third = budget.acquire(30).unwrap();
        drop(second);
        drop(third);
        assert!(budget.acquire(100).is_some());
    }
}

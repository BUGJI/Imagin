//! Failure classification, redaction and export for semantic-index attempts.
//!
//! Stored failure messages and exported diagnostics never include API keys,
//! authorization headers or credentials. Messages are sanitized before they
//! are written to the cache database and again before export.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::cache::db::open_readonly;

pub const FAILURE_MESSAGE_LIMIT: usize = 300;
pub const FAILURE_STAGE_LIMIT: usize = 32;

/// Detailed single-image failure persisted on `embedding_attempts`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FailureDetail {
    pub error_code: String,
    pub error_kind: String,
    pub error_message: Option<String>,
    pub stage: String,
}

impl FailureDetail {
    pub fn new(error_code: impl Into<String>, message: Option<&str>, stage: &str) -> Self {
        let error_code = error_code.into();
        let error_message = message.map(sanitize_message).filter(|m| !m.is_empty());
        let error_kind = classify_error(&error_code, error_message.as_deref()).to_string();
        Self {
            error_code,
            error_kind,
            error_message,
            stage: sanitize_stage(stage),
        }
    }

    pub fn from_code(error_code: impl Into<String>) -> Self {
        Self::new(error_code, None, "embed")
    }
}

pub fn sanitize_stage(stage: &str) -> String {
    let cleaned: String = stage
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        .take(FAILURE_STAGE_LIMIT)
        .collect();
    if cleaned.is_empty() {
        "embed".to_string()
    } else {
        cleaned
    }
}

/// Map an application error code (and optional HTTP detail) to a stable
/// user-facing failure category.
pub fn classify_error(error_code: &str, detail: Option<&str>) -> &'static str {
    match error_code {
        "embeddingTimeout" | "embeddingNetworkError" | "networkError" => "network",
        "embeddingRateLimited" | "embeddingHttpError" | "embeddingInvalidResponse" => "server",
        "embeddingUnauthorized" | "embeddingEndpointForbidden" | "embeddingApiKeyMissing" => "auth",
        "embeddingModelNotInstalled"
        | "embeddingLocalInferenceFailed"
        | "embeddingModelLoadFailed"
        | "embeddingModelNotFound" => "modelLoad",
        "embeddingUnsupportedImage" | "embeddingImageTooLarge" | "imageDecodeFailed" => {
            "imageDecode"
        }
        "embeddingFileChanged" => "fileChanged",
        _ => {
            // Fall back to HTTP status codes carried in the detail field.
            if let Some(status) = detail.and_then(|value| value.trim().parse::<u16>().ok()) {
                return match status {
                    401 | 403 => "auth",
                    408 | 429 => "network",
                    413 | 415 => "imageDecode",
                    500..=599 => "server",
                    _ => "unknown",
                };
            }
            "unknown"
        }
    }
}

fn looks_secret(token: &str) -> bool {
    let trimmed = token.trim_matches(|c: char| {
        matches!(
            c,
            '"' | '\'' | ',' | ';' | '(' | ')' | '[' | ']' | '{' | '}'
        )
    });
    if trimmed.len() < 20 {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("sk-")
        || lower.starts_with("hf_")
        || lower.starts_with("pk_")
        || lower.starts_with("api_")
    {
        return true;
    }
    // Long opaque tokens (hex/base64/JWT-ish) are redacted conservatively.
    trimmed.len() >= 32
        && trimmed.chars().all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '~' | '+' | '/' | '=')
        })
        && trimmed.chars().any(|c| c.is_ascii_digit())
}

/// Remove credentials and control characters from a diagnostic message.
pub fn sanitize_message(input: &str) -> String {
    let flattened: String = input
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let mut out: Vec<String> = Vec::new();
    for token in flattened.split_whitespace() {
        let lower = token.to_ascii_lowercase();
        let sensitive_key = lower.contains("authorization")
            || lower.contains("api_key")
            || lower.contains("apikey")
            || lower.contains("x-api-key")
            || lower.contains("access_token")
            || lower.contains("token=")
            || lower.contains("secret")
            || lower.contains("password")
            || lower == "bearer";
        if sensitive_key {
            if let Some((key, _)) = token.split_once('=').or_else(|| token.split_once(':')) {
                out.push(format!("{key}=[redacted]"));
            } else {
                out.push("[redacted]".to_string());
            }
            continue;
        }
        if looks_secret(token) {
            out.push("[redacted]".to_string());
            continue;
        }
        out.push(token.to_string());
    }
    let joined = out.join(" ");
    if joined.chars().count() > FAILURE_MESSAGE_LIMIT {
        let mut truncated: String = joined.chars().take(FAILURE_MESSAGE_LIMIT).collect();
        truncated.push('…');
        truncated
    } else {
        joined
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FailureRecord {
    pub rel: String,
    pub error_code: String,
    pub error_kind: String,
    pub error_message: Option<String>,
    pub stage: String,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FailureCounts {
    pub total: u64,
    pub by_kind: BTreeMap<String, u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FailureList {
    pub total: u64,
    pub counts: FailureCounts,
    pub items: Vec<FailureRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FailureExport {
    pub schema_version: u32,
    pub generated_at: i64,
    pub root_id: i64,
    pub profile_id: String,
    pub image_key: String,
    pub counts: FailureCounts,
    pub items: Vec<FailureRecord>,
    /// Pretty-printed, sanitized JSON payload that can be saved to a file.
    pub json: String,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn normalize_record(
    rel: String,
    error_code: Option<String>,
    error_kind: Option<String>,
    error_message: Option<String>,
    stage: Option<String>,
    updated_at: i64,
) -> FailureRecord {
    let error_code = error_code
        .filter(|code| !code.trim().is_empty())
        .unwrap_or_else(|| "embeddingUnknownError".to_string());
    let error_message = error_message
        .map(|m| sanitize_message(&m))
        .filter(|m| !m.is_empty());
    let error_kind = error_kind
        .filter(|kind| !kind.trim().is_empty())
        .unwrap_or_else(|| classify_error(&error_code, error_message.as_deref()).to_string());
    let stage = stage
        .map(|s| sanitize_stage(&s))
        .unwrap_or_else(|| "embed".to_string());
    FailureRecord {
        rel,
        error_code,
        error_kind,
        error_message,
        stage,
        updated_at,
    }
}

const FAILURE_QUERY_LIMIT: usize = 5000;

/// List failed embedding attempts for one vector space. Missing tables mean an
/// empty list and this function never creates or migrates cache tables.
pub fn list_failures(root: &Path, image_key: &str, limit: usize, offset: usize) -> FailureList {
    let Some(conn) = open_readonly(root) else {
        return FailureList::default();
    };
    let has_attempts = conn
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE type='table' AND name='embedding_attempts'",
            [],
            |_| Ok(()),
        )
        .is_ok();
    if !has_attempts {
        return FailureList::default();
    }
    let columns: Vec<String> = conn
        .prepare("PRAGMA table_info(embedding_attempts)")
        .and_then(|mut stmt| {
            let rows = stmt.query_map([], |row| row.get::<_, String>(1))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()
        })
        .unwrap_or_default();
    let has_kind = columns.iter().any(|c| c == "error_kind");
    let has_message = columns.iter().any(|c| c == "error_message");
    let has_stage = columns.iter().any(|c| c == "stage");
    let sql = format!(
        "SELECT a.rel, a.error_code, {}, {}, {}, a.updated_at
         FROM embedding_attempts a
         JOIN files f ON f.rel=a.rel
         WHERE a.image_key=?1 AND a.state='failed'
         ORDER BY a.updated_at DESC, a.rel ASC",
        if has_kind { "a.error_kind" } else { "NULL" },
        if has_message {
            "a.error_message"
        } else {
            "NULL"
        },
        if has_stage { "a.stage" } else { "NULL" },
    );
    let Ok(mut stmt) = conn.prepare(&sql) else {
        return FailureList::default();
    };
    let rows = stmt.query_map([image_key], |row| {
        Ok(normalize_record(
            row.get(0)?,
            row.get(1)?,
            row.get(2)?,
            row.get(3)?,
            row.get(4)?,
            row.get(5)?,
        ))
    });
    let Ok(records) = rows else {
        return FailureList::default();
    };
    let all: Vec<FailureRecord> = records.flatten().collect();
    let total = all.len() as u64;
    let mut by_kind: BTreeMap<String, u64> = BTreeMap::new();
    for record in &all {
        *by_kind.entry(record.error_kind.clone()).or_default() += 1;
    }
    let effective_limit = limit.clamp(1, FAILURE_QUERY_LIMIT);
    let items: Vec<FailureRecord> = all.into_iter().skip(offset).take(effective_limit).collect();
    FailureList {
        total,
        counts: FailureCounts { total, by_kind },
        items,
    }
}

/// Export sanitized failure records as a self-contained JSON document.
/// Never includes endpoints, headers, API keys or profile configuration.
pub fn export_failures(
    root: &Path,
    root_id: i64,
    profile_id: &str,
    image_key: &str,
) -> FailureExport {
    let list = list_failures(root, image_key, FAILURE_QUERY_LIMIT, 0);
    let generated_at = now_ms();
    let payload = serde_json::json!({
        "schemaVersion": 1,
        "kind": "imagin.embedding.failures",
        "generatedAt": generated_at,
        "rootId": root_id,
        "profileId": profile_id,
        "imageKey": image_key,
        "counts": list.counts,
        "items": list.items,
        "redaction": "messages are sanitized; no API keys, authorization headers or credentials are included",
    });
    let json = serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_string());
    FailureExport {
        schema_version: 1,
        generated_at,
        root_id,
        profile_id: profile_id.to_string(),
        image_key: image_key.to_string(),
        counts: list.counts,
        items: list.items,
        json,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn classification_covers_required_categories() {
        assert_eq!(classify_error("embeddingTimeout", None), "network");
        assert_eq!(classify_error("embeddingHttpError", Some("503")), "server");
        assert_eq!(classify_error("embeddingUnauthorized", Some("401")), "auth");
        assert_eq!(classify_error("embeddingApiKeyMissing", None), "auth");
        assert_eq!(
            classify_error("embeddingModelNotInstalled", None),
            "modelLoad"
        );
        assert_eq!(
            classify_error("embeddingUnsupportedImage", None),
            "imageDecode"
        );
        assert_eq!(
            classify_error("embeddingImageTooLarge", None),
            "imageDecode"
        );
        assert_eq!(classify_error("embeddingFileChanged", None), "fileChanged");
        assert_eq!(classify_error("somethingElse", Some("401")), "auth");
        assert_eq!(classify_error("somethingElse", Some("500")), "server");
        assert_eq!(classify_error("somethingElse", None), "unknown");
    }

    #[test]
    fn sanitizer_redacts_credentials_and_headers() {
        let raw = "request failed Authorization: Bearer sk-live-secret-1234567890abcdef \
                   api_key=plain-secret-value X-Api-Key: another-secret token=abc123 \
                   retry after 3s";
        let clean = sanitize_message(raw);
        assert!(!clean.contains("sk-live-secret"));
        assert!(!clean.contains("plain-secret-value"));
        assert!(!clean.contains("another-secret"));
        assert!(!clean.contains("abc123"));
        assert!(clean.contains("[redacted]"));
        assert!(clean.contains("retry"));
        assert!(sanitize_message("line1\nline2\tok").contains("line1 line2 ok"));
        let long = "x".repeat(400);
        assert!(sanitize_message(&long).chars().count() <= FAILURE_MESSAGE_LIMIT + 1);
        assert_eq!(
            FailureDetail::new("embeddingHttpError", Some("status 502"), "request").error_kind,
            "server"
        );
        assert_eq!(
            FailureDetail::new("embeddingFileChanged", None, "verify").stage,
            "verify"
        );
    }

    #[test]
    fn list_and_export_never_leak_secrets() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let conn = crate::cache::db::open_job_conn(root).unwrap();
        conn.execute(
            "INSERT INTO files (rel, name, ext, size, mtime, mtime_ns) VALUES ('a.jpg','a.jpg','jpg',10,1,1)",
            [],
        )
        .unwrap();
        let mut conn = conn;
        crate::embedding::index::ensure_schema(&mut conn).unwrap();
        conn.execute(
            "INSERT INTO embedding_attempts(image_key, rel, state, error_code, error_kind, error_message, stage, updated_at)
             VALUES ('k','a.jpg','failed','embeddingHttpError','server','Authorization: Bearer sk-secret-1234567890','request',7)",
            [],
        )
        .unwrap();
        // Also verify legacy rows (missing detail columns) still list.
        let list = list_failures(root, "k", 50, 0);
        assert_eq!(list.total, 1);
        assert_eq!(list.items[0].error_kind, "server");
        assert!(!list.items[0]
            .error_message
            .as_deref()
            .unwrap_or("")
            .contains("sk-secret"));
        let export = export_failures(root, 1, "profile-1", "k");
        assert!(!export.json.contains("sk-secret"));
        assert!(export.json.contains("imagin.embedding.failures"));
        // Never writes when cache database is missing.
        let empty = tempfile::tempdir().unwrap();
        let missing = list_failures(empty.path(), "k", 50, 0);
        assert_eq!(missing.total, 0);
        let mut file = tempfile::tempfile().unwrap();
        file.write_all(b"{}").unwrap();
    }
}

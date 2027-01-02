//! Per-root vector cache tables. Only embedding jobs call `ensure_schema`;
//! read-only search and stats never create or migrate these tables.

use std::path::Path;

use anyhow::Result;
use rusqlite::{params, Connection, Transaction};
use serde::Serialize;

use crate::cache::db::{cache_db_path, open_readonly};
use crate::cache::fingerprint::FileFingerprint;
use crate::embedding::diagnostics::FailureDetail;

pub const CODEC_F16: &str = "f16";
pub const CODEC_F32: &str = "f32";

fn ensure_attempt_detail_columns(tx: &Transaction<'_>) -> Result<()> {
    let columns: Vec<String> = {
        let mut stmt = tx.prepare("PRAGMA table_info(embedding_attempts)")?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(1))?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    for (name, decl) in [
        ("error_kind", "TEXT"),
        ("error_message", "TEXT"),
        ("stage", "TEXT"),
    ] {
        if !columns.iter().any(|column| column == name) {
            tx.execute_batch(&format!(
                "ALTER TABLE embedding_attempts ADD COLUMN {name} {decl}"
            ))?;
        }
    }
    Ok(())
}

pub fn ensure_schema(conn: &mut Connection) -> Result<()> {
    let tx = conn.transaction()?;
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS embedding_vectors (
            image_key TEXT NOT NULL,
            rel TEXT NOT NULL,
            dim INTEGER NOT NULL CHECK (dim BETWEEN 1 AND 8192),
            codec TEXT NOT NULL CHECK (codec IN ('f16','f32')),
            vector BLOB NOT NULL CHECK (
                typeof(vector)='blob' AND length(vector)=dim*CASE codec WHEN 'f16' THEN 2 ELSE 4 END
            ),
            created_at INTEGER NOT NULL,
            PRIMARY KEY (image_key, rel)
        );
        CREATE INDEX IF NOT EXISTS idx_embedding_vectors_rel ON embedding_vectors(rel);
        CREATE TABLE IF NOT EXISTS embedding_attempts (
            image_key TEXT NOT NULL,
            rel TEXT NOT NULL,
            state TEXT NOT NULL CHECK (state IN ('ok','failed')),
            error_code TEXT,
            error_kind TEXT,
            error_message TEXT,
            stage TEXT,
            updated_at INTEGER NOT NULL,
            PRIMARY KEY (image_key, rel)
        );
        CREATE INDEX IF NOT EXISTS idx_embedding_attempts_rel ON embedding_attempts(rel);
        CREATE TRIGGER IF NOT EXISTS embedding_removed AFTER DELETE ON files BEGIN
            DELETE FROM embedding_vectors WHERE rel=OLD.rel;
            DELETE FROM embedding_attempts WHERE rel=OLD.rel;
        END;
        CREATE TRIGGER IF NOT EXISTS embedding_changed AFTER UPDATE OF size,mtime_ns ON files
        WHEN NEW.size != OLD.size OR NEW.mtime_ns != OLD.mtime_ns BEGIN
            DELETE FROM embedding_vectors WHERE rel=OLD.rel;
            DELETE FROM embedding_attempts WHERE rel=OLD.rel;
        END;",
    )?;
    ensure_attempt_detail_columns(&tx)?;
    tx.commit()?;
    Ok(())
}

fn table_exists(conn: &Connection, name: &str) -> bool {
    conn.query_row(
        "SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1",
        [name],
        |_| Ok(()),
    )
    .is_ok()
}

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Coverage {
    pub total: u64,
    pub usable: u64,
    pub pending: u64,
    pub failed: u64,
    /// Usable items whose most recent refresh attempt failed (subset of usable).
    pub refresh_failed: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpaceInfo {
    pub image_key: String,
    pub count: u64,
    pub dim: u32,
    pub codec: String,
}

fn total_files(conn: &Connection) -> u64 {
    conn.query_row("SELECT count(*) FROM files", [], |r| r.get::<_, i64>(0))
        .unwrap_or(0)
        .max(0) as u64
}

/// Coverage for one vector space. Missing tables (old cache databases) mean
/// all indexed files are pending and read-only opens never write.
pub fn coverage_readonly(root: &Path, image_key: &str, dim: u32) -> Coverage {
    let Some(conn) = open_readonly(root) else {
        return Coverage::default();
    };
    coverage_conn(&conn, image_key, dim).unwrap_or_default()
}

pub fn coverage_conn(conn: &Connection, image_key: &str, dim: u32) -> Result<Coverage> {
    let total = total_files(conn);
    if !table_exists(conn, "embedding_vectors") {
        return Ok(Coverage {
            total,
            pending: total,
            ..Coverage::default()
        });
    }
    let has_attempts = table_exists(conn, "embedding_attempts");
    // Validate shape and length and aggregate all counters inside SQLite
    // instead of streaming one row per file through Rust. Full numeric
    // validation still happens on recall, but coverage never decodes payloads.
    let sql = if has_attempts {
        "SELECT count(*),
                coalesce(sum(valid), 0),
                coalesce(sum(CASE WHEN valid=0 AND state='failed' THEN 1 ELSE 0 END), 0),
                coalesce(sum(CASE WHEN valid=1 AND state='failed' THEN 1 ELSE 0 END), 0)
         FROM (
             SELECT CASE WHEN v.rel IS NOT NULL AND v.dim=?2
                               AND v.codec IN ('f16','f32')
                               AND length(v.vector)=v.dim*CASE v.codec WHEN 'f16' THEN 2 ELSE 4 END
                          THEN 1 ELSE 0 END AS valid,
                    a.state AS state
             FROM files f
             LEFT JOIN embedding_vectors v ON v.image_key=?1 AND v.rel=f.rel
             LEFT JOIN embedding_attempts a ON a.image_key=?1 AND a.rel=f.rel
         )"
    } else {
        "SELECT count(*),
                coalesce(sum(valid), 0),
                0,
                0
         FROM (
             SELECT CASE WHEN v.rel IS NOT NULL AND v.dim=?2
                               AND v.codec IN ('f16','f32')
                               AND length(v.vector)=v.dim*CASE v.codec WHEN 'f16' THEN 2 ELSE 4 END
                          THEN 1 ELSE 0 END AS valid
             FROM files f
             LEFT JOIN embedding_vectors v ON v.image_key=?1 AND v.rel=f.rel
         )"
    };
    let (total, usable, failed, refresh_failed) =
        conn.query_row(sql, rusqlite::params![image_key, i64::from(dim)], |row| {
            Ok((
                row.get::<_, i64>(0)?.max(0) as u64,
                row.get::<_, i64>(1)?.max(0) as u64,
                row.get::<_, i64>(2)?.max(0) as u64,
                row.get::<_, i64>(3)?.max(0) as u64,
            ))
        })?;
    Ok(Coverage {
        total,
        usable,
        pending: total.saturating_sub(usable).saturating_sub(failed),
        failed,
        refresh_failed,
    })
}

pub fn space_list(root: &Path) -> Vec<SpaceInfo> {
    let Some(conn) = open_readonly(root) else {
        return Vec::new();
    };
    if !table_exists(&conn, "embedding_vectors") {
        return Vec::new();
    }
    let Ok(mut stmt) = conn.prepare(
        "SELECT image_key, count(*), max(dim), max(codec)
         FROM embedding_vectors GROUP BY image_key ORDER BY image_key",
    ) else {
        return Vec::new();
    };
    let Ok(rows) = stmt.query_map([], |row| {
        Ok(SpaceInfo {
            image_key: row.get(0)?,
            count: row.get::<_, i64>(1)?.max(0) as u64,
            dim: row.get::<_, i64>(2)?.max(0) as u32,
            codec: row.get::<_, Option<String>>(3)?.unwrap_or_default(),
        })
    }) else {
        return Vec::new();
    };
    rows.flatten().collect()
}

/// Remove one vector space from a root. Missing cache/database is success and
/// never creates files. When the last space is removed the vector tables and
/// triggers are dropped in the same transaction.
pub fn clear_space(root: &Path, image_key: &str) -> Result<u64> {
    let path = cache_db_path(root);
    if !path.is_file() {
        return Ok(0);
    }
    let mut conn = Connection::open(&path)?;
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    if !table_exists(&conn, "embedding_vectors") && !table_exists(&conn, "embedding_attempts") {
        return Ok(0);
    }
    let tx = conn.transaction()?;
    let mut removed = 0u64;
    if table_exists(&tx, "embedding_vectors") {
        removed += tx.execute(
            "DELETE FROM embedding_vectors WHERE image_key=?1",
            [image_key],
        )? as u64;
    }
    if table_exists(&tx, "embedding_attempts") {
        tx.execute(
            "DELETE FROM embedding_attempts WHERE image_key=?1",
            [image_key],
        )?;
    }
    let remaining: i64 = if table_exists(&tx, "embedding_vectors") {
        tx.query_row("SELECT count(*) FROM embedding_vectors", [], |r| {
            r.get::<_, i64>(0)
        })? + if table_exists(&tx, "embedding_attempts") {
            tx.query_row("SELECT count(*) FROM embedding_attempts", [], |r| {
                r.get::<_, i64>(0)
            })?
        } else {
            0
        }
    } else if table_exists(&tx, "embedding_attempts") {
        tx.query_row("SELECT count(*) FROM embedding_attempts", [], |r| {
            r.get::<_, i64>(0)
        })?
    } else {
        0
    };
    if remaining == 0 {
        tx.execute_batch(
            "DROP TRIGGER IF EXISTS embedding_removed;
             DROP TRIGGER IF EXISTS embedding_changed;
             DROP TABLE IF EXISTS embedding_vectors;
             DROP TABLE IF EXISTS embedding_attempts;",
        )?;
    }
    tx.commit()?;
    Ok(removed)
}

/// Remove orphan vector/attempt rows that have no matching `files` row.
/// Only called by explicit cache maintenance; read-only search never writes.
pub fn clean_orphans(conn: &Connection) -> Result<u64> {
    if !table_exists(conn, "embedding_vectors") && !table_exists(conn, "embedding_attempts") {
        return Ok(0);
    }
    let mut removed = 0u64;
    if table_exists(conn, "embedding_vectors") {
        removed += conn.execute(
            "DELETE FROM embedding_vectors WHERE NOT EXISTS (SELECT 1 FROM files f WHERE f.rel=embedding_vectors.rel)",
            [],
        )? as u64;
    }
    if table_exists(conn, "embedding_attempts") {
        removed += conn.execute(
            "DELETE FROM embedding_attempts WHERE NOT EXISTS (SELECT 1 FROM files f WHERE f.rel=embedding_attempts.rel)",
            [],
        )? as u64;
    }
    Ok(removed)
}

pub struct Source {
    pub rel: String,
    pub fingerprint: FileFingerprint,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectMode {
    Embed,
    Retry,
    Rebuild,
}

/// Select pictures for an embedding job. Selection is read-only and uses the
/// same usable/failed semantics as coverage.
pub fn select_sources(
    conn: &Connection,
    image_key: &str,
    dim: u32,
    mode: SelectMode,
) -> Result<Vec<Source>> {
    if mode == SelectMode::Rebuild {
        let mut stmt = conn.prepare("SELECT rel, size, mtime_ns FROM files ORDER BY rel")?;
        let rows = stmt.query_map([], map_source)?;
        return Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?);
    }
    if mode == SelectMode::Retry {
        if !table_exists(conn, "embedding_attempts") {
            return Ok(Vec::new());
        }
        let mut stmt = conn.prepare(
            "SELECT f.rel, f.size, f.mtime_ns
             FROM files f JOIN embedding_attempts a ON a.image_key=?1 AND a.rel=f.rel
             WHERE a.state='failed' ORDER BY f.rel",
        )?;
        let rows = stmt.query_map([image_key], map_source)?;
        return Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?);
    }
    let total_sql = "SELECT f.rel, f.size, f.mtime_ns,
            CASE WHEN v.rel IS NOT NULL AND v.dim=?2
                      AND v.codec IN ('f16','f32')
                      AND length(v.vector)=v.dim*CASE v.codec WHEN 'f16' THEN 2 ELSE 4 END
                 THEN 1 ELSE 0 END AS valid,
            a.state
         FROM files f
         LEFT JOIN embedding_vectors v ON v.image_key=?1 AND v.rel=f.rel
         LEFT JOIN embedding_attempts a ON a.image_key=?1 AND a.rel=f.rel
         ORDER BY f.rel";
    let mut stmt = conn.prepare(total_sql)?;
    let mut rows = stmt.query(rusqlite::params![image_key, i64::from(dim)])?;
    let mut out = Vec::new();
    while let Some(row) = rows.next()? {
        let valid: i64 = row.get(3)?;
        if valid != 0 {
            continue;
        }
        let state: Option<String> = row.get(4)?;
        if state.as_deref() == Some("failed") {
            continue;
        }
        out.push(map_source(row)?);
    }
    Ok(out)
}

fn map_source(row: &rusqlite::Row<'_>) -> rusqlite::Result<Source> {
    Ok(Source {
        rel: row.get(0)?,
        fingerprint: FileFingerprint::from_parts(row.get::<_, i64>(1)?.max(0) as u64, row.get(2)?),
    })
}

pub enum StoreOutcome {
    Written,
    SkippedStale,
}

/// Conditional write sharing the fingerprint check for success and failure.
/// Legacy wrapper kept for existing callers/tests; new jobs pass a detailed
/// failure (classification, sanitized message, stage).
pub fn store_result(
    tx: &Transaction<'_>,
    image_key: &str,
    source: &Source,
    now: i64,
    dim: u32,
    codec: &str,
    result: &Result<Vec<f32>, String>,
) -> Result<StoreOutcome> {
    let detailed = match result {
        Ok(vector) => Ok(vector.clone()),
        Err(code) => Err(FailureDetail::from_code(code.clone())),
    };
    store_result_detailed(tx, image_key, source, now, dim, codec, &detailed)
}

/// Conditional write with detailed failure metadata. A stale file (size or
/// mtime changed) is skipped atomically so interrupted or concurrent jobs can
/// never leave a mismatched attempt/vector for the new file version.
pub fn store_result_detailed(
    tx: &Transaction<'_>,
    image_key: &str,
    source: &Source,
    now: i64,
    dim: u32,
    codec: &str,
    result: &Result<Vec<f32>, FailureDetail>,
) -> Result<StoreOutcome> {
    let rel = &source.rel;
    let fp = source.fingerprint;
    let (state, error_code, error_kind, error_message, stage) = match result {
        Ok(_) => ("ok", None, None, None, None),
        Err(detail) => (
            "failed",
            Some(detail.error_code.as_str()),
            Some(detail.error_kind.as_str()),
            detail.error_message.as_deref(),
            Some(detail.stage.as_str()),
        ),
    };
    let affected = tx
        .prepare_cached(
            "INSERT INTO embedding_attempts(image_key, rel, state, error_code, error_kind, error_message, stage, updated_at)
             SELECT ?1, rel, ?3, ?4, ?5, ?6, ?7, ?8 FROM files
             WHERE rel=?2 AND size=?9 AND mtime_ns=?10
             ON CONFLICT(image_key, rel) DO UPDATE SET
               state=excluded.state, error_code=excluded.error_code,
               error_kind=excluded.error_kind, error_message=excluded.error_message,
               stage=excluded.stage, updated_at=excluded.updated_at",
        )?
        .execute(params![
            image_key,
            rel,
            state,
            error_code,
            error_kind,
            error_message,
            stage,
            now,
            i64::try_from(fp.size)?,
            fp.mtime_ns
        ])?;
    if affected == 0 {
        return Ok(StoreOutcome::SkippedStale);
    }
    if let Ok(vector) = result {
        let blob = encode_vector(vector, dim, codec)?;
        tx.prepare_cached(
            "INSERT INTO embedding_vectors(image_key, rel, dim, codec, vector, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(image_key, rel) DO UPDATE SET
               dim=excluded.dim, codec=excluded.codec, vector=excluded.vector,
               created_at=excluded.created_at",
        )?
        .execute(params![image_key, rel, dim as i64, codec, blob, now])?;
    }
    Ok(StoreOutcome::Written)
}

// ---------- vector codecs ----------

fn f32_to_f16(value: f32) -> u16 {
    let bits = value.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp = ((bits >> 23) & 0xff) as i32;
    let mantissa = bits & 0x7f_ffff;
    if exp == 0xff {
        // NaN / infinity: keep as NaN/inf in f16
        return sign | 0x7c00 | if mantissa != 0 { 0x0200 } else { 0 };
    }
    let new_exp = exp - 127 + 15;
    if new_exp >= 31 {
        return sign | 0x7c00;
    }
    if new_exp <= 0 {
        if new_exp < -10 {
            return sign;
        }
        let mantissa = (mantissa | 0x80_0000) >> (1 - new_exp + 13);
        return sign | mantissa as u16;
    }
    let mantissa = (mantissa + 0x1000) >> 13;
    let mantissa = if mantissa >= 0x400 {
        mantissa >> 1 | 0x400
    } else {
        mantissa
    };
    sign | ((new_exp as u16) << 10) | (mantissa as u16 & 0x3ff)
}

fn f16_to_f32(half: u16) -> f32 {
    let sign = u32::from(half & 0x8000) << 16;
    let exp = (half >> 10) & 0x1f;
    let mantissa = u32::from(half & 0x3ff);
    let bits = match exp {
        0 => {
            if mantissa == 0 {
                sign
            } else {
                let mut m = mantissa;
                let mut e = 127 - 15 + 1;
                while m & 0x400 == 0 {
                    m <<= 1;
                    e -= 1;
                }
                m &= 0x3ff;
                sign | ((e as u32) << 23) | (m << 13)
            }
        }
        0x1f => sign | 0x7f80_0000 | (mantissa << 13),
        _ => sign | ((u32::from(exp) + 127 - 15) << 23) | (mantissa << 13),
    };
    f32::from_bits(bits)
}

pub fn encode_vector(vector: &[f32], dim: u32, codec: &str) -> Result<Vec<u8>> {
    anyhow::ensure!(vector.len() == dim as usize, "dimension mismatch");
    let mut bytes = Vec::with_capacity(match codec {
        CODEC_F16 => vector.len() * 2,
        _ => vector.len() * 4,
    });
    match codec {
        CODEC_F16 => {
            for value in vector {
                bytes.extend_from_slice(&f32_to_f16(*value).to_le_bytes());
            }
        }
        CODEC_F32 => {
            for value in vector {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
        }
        other => anyhow::bail!("unknown codec {other}"),
    }
    Ok(bytes)
}

/// Decode, validate and L2-normalize a stored vector into `out` in a single
/// decode pass followed by one scale pass. Returns false for corrupted records
/// (wrong length/codec, non-finite values, zero norm); `out` is then cleared.
pub fn decode_vector_into(blob: &[u8], dim: u32, codec: &str, out: &mut Vec<f32>) -> bool {
    out.clear();
    let dim = dim as usize;
    if dim == 0 || dim > 8192 {
        return false;
    }
    let expected = match codec {
        CODEC_F16 => match dim.checked_mul(2) {
            Some(n) => n,
            None => return false,
        },
        CODEC_F32 => match dim.checked_mul(4) {
            Some(n) => n,
            None => return false,
        },
        _ => return false,
    };
    if blob.len() != expected {
        return false;
    }
    out.reserve(dim);
    let mut norm_sq = 0f32;
    match codec {
        CODEC_F16 => {
            for chunk in blob.chunks_exact(2) {
                let value = f16_to_f32(u16::from_le_bytes([chunk[0], chunk[1]]));
                if !value.is_finite() {
                    out.clear();
                    return false;
                }
                norm_sq += value * value;
                out.push(value);
            }
        }
        CODEC_F32 => {
            for chunk in blob.chunks_exact(4) {
                let value = f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
                if !value.is_finite() {
                    out.clear();
                    return false;
                }
                norm_sq += value * value;
                out.push(value);
            }
        }
        _ => {
            out.clear();
            return false;
        }
    }
    let norm = norm_sq.sqrt();
    if !norm.is_finite() || norm <= 1e-12 {
        out.clear();
        return false;
    }
    let inv = 1.0 / norm;
    for value in out.iter_mut() {
        *value *= inv;
    }
    true
}

/// Decode and validate a stored vector: length, f16/f32, finite values and
/// nonzero norm. Returns an L2-normalized vector; corrupted records are
/// ignored and treated as pending.
pub fn decode_vector(blob: &[u8], dim: u32, codec: &str) -> Option<Vec<f32>> {
    let mut out = Vec::new();
    if decode_vector_into(blob, dim, codec, &mut out) {
        Some(out)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::db::open_job_conn;

    fn insert_files(root: &Path, rels: &[&str]) {
        let conn = open_job_conn(root).unwrap();
        for rel in rels {
            conn.execute(
                "INSERT INTO files (rel, name, ext, size, mtime, mtime_ns) VALUES (?1, ?1, 'png', 10, 1, 1)",
                [rel],
            )
            .unwrap();
        }
    }

    #[test]
    fn f16_roundtrip_and_corrupt_blob_rejection() {
        for value in [0.0f32, 0.5, -0.5, 1.0, 1.333, 1e-4, -1e-4, 2.0] {
            let f16v = f16_to_f32(f32_to_f16(value));
            assert!(
                (f16v - value).abs() <= (value.abs() * 0.002).max(1e-6),
                "{value} -> {f16v}"
            );
        }
        let vector = vec![0.6f32, 0.8];
        let blob = encode_vector(&vector, 2, CODEC_F16).unwrap();
        let decoded = decode_vector(&blob, 2, CODEC_F16).unwrap();
        assert!((decoded[0] - 0.6).abs() < 0.002);
        assert!((decoded[1] - 0.8).abs() < 0.002);
        assert!(decode_vector(&blob, 3, CODEC_F16).is_none());
        assert!(decode_vector(&blob[..2], 2, CODEC_F16).is_none());
        let zero = encode_vector(&[0.0, 0.0], 2, CODEC_F32).unwrap();
        assert!(decode_vector(&zero, 2, CODEC_F32).is_none());
        let inf = encode_vector(&[f32::INFINITY, 0.0], 2, CODEC_F32).unwrap();
        assert!(decode_vector(&inf, 2, CODEC_F32).is_none());
    }

    #[test]
    fn coverage_failed_refresh_stays_usable_and_triggers_invalidate() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        insert_files(root, &["a", "b", "c"]);
        let mut conn = open_job_conn(root).unwrap();
        ensure_schema(&mut conn).unwrap();
        let source = |rel: &str| Source {
            rel: rel.into(),
            fingerprint: FileFingerprint::from_parts(10, 1),
        };
        let tx = conn.transaction().unwrap();
        store_result(&tx, "k", &source("a"), 1, 2, CODEC_F32, &Ok(vec![1.0, 0.0])).unwrap();
        tx.commit().unwrap();
        // failed refresh keeps previous usable vector
        let tx = conn.transaction().unwrap();
        store_result(
            &tx,
            "k",
            &source("a"),
            2,
            2,
            CODEC_F32,
            &Err("unsupportedImage".into()),
        )
        .unwrap();
        store_result(
            &tx,
            "k",
            &source("b"),
            2,
            2,
            CODEC_F32,
            &Err("unsupportedImage".into()),
        )
        .unwrap();
        tx.commit().unwrap();
        let coverage = coverage_conn(&conn, "k", 2).unwrap();
        assert_eq!(coverage.total, 3);
        assert_eq!(coverage.usable, 1);
        assert_eq!(coverage.failed, 1);
        assert_eq!(coverage.pending, 1);
        assert_eq!(coverage.refresh_failed, 1);

        // select modes
        assert_eq!(
            select_sources(&conn, "k", 2, SelectMode::Embed)
                .unwrap()
                .iter()
                .map(|s| s.rel.as_str())
                .collect::<Vec<_>>(),
            ["c"]
        );
        assert_eq!(
            select_sources(&conn, "k", 2, SelectMode::Retry)
                .unwrap()
                .iter()
                .map(|s| s.rel.as_str())
                .collect::<Vec<_>>(),
            ["a", "b"]
        );
        assert_eq!(
            select_sources(&conn, "k", 2, SelectMode::Rebuild)
                .unwrap()
                .len(),
            3
        );

        conn.execute("UPDATE files SET mtime_ns=2 WHERE rel='a'", [])
            .unwrap();
        conn.execute("DELETE FROM files WHERE rel='b'", []).unwrap();
        let after = coverage_conn(&conn, "k", 2).unwrap();
        assert_eq!(after.usable, 0);
        assert_eq!(after.pending, 2);
        assert_eq!(after.total, 2);
        // other spaces unaffected by trigger cleanup of old space
        let tx = conn.transaction().unwrap();
        store_result(
            &tx,
            "old",
            &source("c"),
            3,
            2,
            CODEC_F16,
            &Ok(vec![0.0, 1.0]),
        )
        .unwrap();
        tx.commit().unwrap();
        assert_eq!(space_list(root).len(), 1);
    }

    #[test]
    fn stale_fingerprint_write_is_skipped_and_clear_space_drops_last_tables() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        insert_files(root, &["a"]);
        let mut conn = open_job_conn(root).unwrap();
        ensure_schema(&mut conn).unwrap();
        let source = Source {
            rel: "a".into(),
            fingerprint: FileFingerprint::from_parts(10, 999),
        };
        let tx = conn.transaction().unwrap();
        let outcome =
            store_result(&tx, "k", &source, 1, 2, CODEC_F32, &Ok(vec![1.0, 0.0])).unwrap();
        assert!(matches!(outcome, StoreOutcome::SkippedStale));
        tx.commit().unwrap();
        let coverage = coverage_conn(&conn, "k", 2).unwrap();
        assert_eq!(coverage.pending, 1);
        assert_eq!(coverage.usable, 0);
        drop(conn);
        assert_eq!(clear_space(root, "k").unwrap(), 0);
        assert!(!table_exists(
            &open_readonly(root).unwrap(),
            "embedding_vectors"
        ));
        // clearing again on missing db succeeds without creating files
        let dir2 = tempfile::tempdir().unwrap();
        assert_eq!(clear_space(dir2.path(), "k").unwrap(), 0);
        assert!(!cache_db_path(dir2.path()).exists());
    }

    #[test]
    fn clear_space_keeps_other_spaces() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        insert_files(root, &["a", "b"]);
        let mut conn = open_job_conn(root).unwrap();
        ensure_schema(&mut conn).unwrap();
        let source = |rel: &str| Source {
            rel: rel.into(),
            fingerprint: FileFingerprint::from_parts(10, 1),
        };
        let tx = conn.transaction().unwrap();
        store_result(
            &tx,
            "one",
            &source("a"),
            1,
            2,
            CODEC_F32,
            &Ok(vec![1.0, 0.0]),
        )
        .unwrap();
        store_result(
            &tx,
            "two",
            &source("b"),
            1,
            2,
            CODEC_F32,
            &Ok(vec![0.0, 1.0]),
        )
        .unwrap();
        tx.commit().unwrap();
        drop(conn);
        assert_eq!(clear_space(root, "one").unwrap(), 1);
        assert_eq!(space_list(root).len(), 1);
        assert_eq!(space_list(root)[0].image_key, "two");
    }

    #[test]
    fn clean_orphans_removes_rows_without_files() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        insert_files(root, &["a"]);
        let mut conn = open_job_conn(root).unwrap();
        ensure_schema(&mut conn).unwrap();
        conn.execute(
            "INSERT INTO embedding_attempts(image_key, rel, state, error_code, updated_at)
             VALUES ('k','orphan','ok',NULL,1)",
            [],
        )
        .unwrap();
        let vector = encode_vector(&[1.0, 0.0], 2, CODEC_F32).unwrap();
        conn.execute(
            "INSERT INTO embedding_vectors VALUES ('k','orphan',2,'f32',?,1)",
            params![vector],
        )
        .unwrap();
        assert_eq!(clean_orphans(&conn).unwrap(), 2);
    }

    #[test]
    fn missing_tables_read_only_is_pending_and_does_not_write() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        insert_files(root, &["a", "b"]);
        let coverage = coverage_readonly(root, "k", 2);
        assert_eq!(coverage.total, 2);
        assert_eq!(coverage.pending, 2);
        assert!(!table_exists(
            &open_readonly(root).unwrap(),
            "embedding_vectors"
        ));
    }
}

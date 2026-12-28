//! OCR is opt-in. Only an OCR job creates these tables, never a search or an ordinary scan.
use std::fmt::Write;
use std::path::Path;

use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::Serialize;
use unicode_normalization::UnicodeNormalization;

use crate::cache::db::open_readonly;
use crate::cache::fingerprint::FileFingerprint;

pub const TEXT_LIMIT: usize = 20_000;

pub fn normalize(text: &str) -> String {
    text.nfkc()
        .collect::<String>()
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// One token per normalized Unicode scalar, including spaces and punctuation.
/// Only [u0-9a-f ] can reach the FTS phrase parser, even for quotes/operators.
pub fn tokens(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3);
    for ch in text.chars() {
        write!(out, "u{:x} ", ch as u32).unwrap();
    }
    out
}

pub fn ensure_schema(conn: &mut Connection) -> Result<()> {
    let tx = conn.transaction()?;
    // A successful result and the most recent attempt can have different profiles.
    // NULL attempt means pending, NULL profile means no successful attempt yet.
    tx.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS ocr_docs(
            id INTEGER PRIMARY KEY, rel TEXT NOT NULL UNIQUE,
            profile TEXT, attempt TEXT, error TEXT,
            text TEXT NOT NULL DEFAULT '', norm TEXT NOT NULL DEFAULT '',
            confidence INTEGER NOT NULL DEFAULT 0,
            recognized_at INTEGER NOT NULL DEFAULT 0
        );
        CREATE VIRTUAL TABLE IF NOT EXISTS ocr_fts USING fts5(
            tokens, tokenize='ascii', content='', contentless_delete=1
        );
        CREATE TRIGGER IF NOT EXISTS ocr_removed AFTER DELETE ON files BEGIN
            DELETE FROM ocr_fts WHERE rowid=(SELECT id FROM ocr_docs WHERE rel=OLD.rel);
            DELETE FROM ocr_docs WHERE rel=OLD.rel;
        END;
        CREATE TRIGGER IF NOT EXISTS ocr_changed AFTER UPDATE OF size,mtime_ns ON files
        WHEN NEW.size != OLD.size OR NEW.mtime_ns != OLD.mtime_ns BEGIN
            DELETE FROM ocr_fts WHERE rowid=(SELECT id FROM ocr_docs WHERE rel=OLD.rel);
            DELETE FROM ocr_docs WHERE rel=OLD.rel;
        END;",
    )?;
    tx.commit()?;
    Ok(())
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub recognized: i64,
    pub with_text: i64,
    pub failed: i64,
    pub pending: i64,
}

pub fn exists(conn: &Connection) -> bool {
    conn.query_row(
        "SELECT 1 FROM sqlite_master WHERE type='table' AND name='ocr_docs'",
        [],
        |_| Ok(()),
    )
    .is_ok()
}

pub fn stats(root: &Path, profile: &str) -> Result<Stats> {
    let Some(conn) = open_readonly(root) else {
        return Ok(Stats::default());
    };
    if !exists(&conn) {
        return Ok(Stats {
            pending: conn.query_row("SELECT count(*) FROM files", [], |r| r.get(0))?,
            ..Stats::default()
        });
    }
    Ok(conn.query_row(
        "SELECT count(d.profile), count(NULLIF(d.text, '')), count(d.error),
        count(*) FILTER (WHERE d.attempt IS NOT ?1)
        FROM files f LEFT JOIN ocr_docs d ON d.rel=f.rel",
        [profile],
        |r| {
            Ok(Stats {
                recognized: r.get(0)?,
                with_text: r.get(1)?,
                failed: r.get(2)?,
                pending: r.get(3)?,
            })
        },
    )?)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Document {
    pub text: String,
    pub profile: String,
    pub recognized_at: i64,
}

pub fn document(root: &Path, rel: &str) -> Result<Option<Document>> {
    let Some(conn) = open_readonly(root) else {
        return Ok(None);
    };
    if !exists(&conn) {
        return Ok(None);
    }
    Ok(conn
        .query_row(
            "SELECT d.text, d.profile, d.recognized_at FROM ocr_docs d
        JOIN files f USING(rel) WHERE d.rel=? AND d.text<>''",
            [rel],
            |r| {
                Ok(Document {
                    text: r.get(0)?,
                    profile: r.get(1)?,
                    recognized_at: r.get(2)?,
                })
            },
        )
        .optional()?)
}

pub fn clear(conn: &mut Connection) -> Result<()> {
    if !exists(conn) {
        return Ok(());
    }
    let tx = conn.transaction()?;
    tx.execute_batch(
        "DROP TRIGGER IF EXISTS ocr_changed; DROP TRIGGER IF EXISTS ocr_removed;
        DROP TABLE IF EXISTS ocr_fts; DROP TABLE ocr_docs;",
    )?;
    tx.commit()?;
    Ok(())
}

pub struct Source {
    pub rel: String,
    pub fingerprint: FileFingerprint,
}

/// Avoid reading the model files on a no-op automatic update.
pub fn needs_work(conn: &Connection, profile: &str) -> rusqlite::Result<bool> {
    if !exists(conn) {
        return conn.query_row("SELECT EXISTS(SELECT 1 FROM files)", [], |r| r.get(0));
    }
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM files f LEFT JOIN ocr_docs d ON d.rel=f.rel
         WHERE d.attempt IS NOT ?1)",
        [profile],
        |r| r.get(0),
    )
}

pub fn pending(conn: &Connection, profile: &str, rebuild: bool) -> Result<Vec<Source>> {
    if rebuild {
        // Persist unfinished work before inference. Keep the old searchable text until replacement.
        conn.execute("UPDATE ocr_docs SET attempt=NULL", [])?;
    }
    let mut stmt = conn.prepare(
        "SELECT f.rel,f.size,f.mtime_ns FROM files f
        LEFT JOIN ocr_docs d ON d.rel=f.rel WHERE d.attempt IS NOT ?1 ORDER BY f.rel",
    )?;
    let rows = stmt.query_map([profile], |r| {
        Ok(Source {
            rel: r.get(0)?,
            fingerprint: FileFingerprint::from_parts(r.get::<_, i64>(1)?.max(0) as u64, r.get(2)?),
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub struct Recognition {
    pub text: String,
    pub confidence: u32,
}

pub fn store(
    tx: &Transaction<'_>,
    source: &Source,
    profile: &str,
    now: i64,
    result: &Result<Recognition, String>,
) -> Result<bool> {
    let rel = &source.rel;
    let fp = source.fingerprint;
    let affected = tx
        .prepare_cached(
            "INSERT INTO ocr_docs(rel,attempt,error)
        SELECT rel,?4,?5 FROM files WHERE rel=?1 AND size=?2 AND mtime_ns=?3
        ON CONFLICT(rel) DO UPDATE SET attempt=excluded.attempt,error=excluded.error",
        )?
        .execute(params![
            rel,
            i64::try_from(fp.size)?,
            fp.mtime_ns,
            profile,
            result.as_ref().err()
        ])?;
    if affected == 0 {
        return Ok(false);
    }
    if let Ok(rec) = result {
        let norm = normalize(&rec.text);
        let id: i64 = tx
            .prepare_cached(
                "UPDATE ocr_docs SET text=?2,norm=?3,confidence=?4,
            profile=attempt,recognized_at=?5 WHERE rel=?1 RETURNING id",
            )?
            .query_row(params![rel, rec.text, norm, rec.confidence, now], |r| {
                r.get(0)
            })?;
        tx.prepare_cached("DELETE FROM ocr_fts WHERE rowid=?")?
            .execute([id])?;
        if !norm.is_empty() {
            tx.prepare_cached("INSERT INTO ocr_fts(rowid,tokens) VALUES(?,?)")?
                .execute(params![id, tokens(&norm)])?;
        }
    }
    Ok(true)
}

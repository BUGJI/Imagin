use std::cmp::Reverse;
use std::collections::HashMap;
use std::path::PathBuf;

use anyhow::Result;
use rusqlite::Connection;
use serde::Serialize;

use super::index::{exists, normalize, tokens, TEXT_LIMIT};
use crate::cache::db::{map_image, search_with};
use crate::models::ImageItem;

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Matched {
    Filename,
    Ocr,
    Both,
}

#[derive(Debug, Serialize)]
pub struct Hit {
    #[serde(flatten)]
    pub item: ImageItem,
    pub matched: Matched,
    pub snippet: Option<String>,
}

#[derive(Clone, Copy, Ord, PartialOrd, Eq, PartialEq)]
struct Rank {
    quality: u8,
    count: usize,
    confidence: u32,
    length: Reverse<usize>,
}

fn snippet(text: &str, offset: usize) -> String {
    let start = text[..offset]
        .char_indices()
        .rev()
        .nth(35)
        .map_or(0, |(i, _)| i);
    let end = text[start..]
        .char_indices()
        .nth(118)
        .map_or(text.len(), |(i, _)| i + start);
    format!(
        "{}{}{}",
        if start > 0 { "…" } else { "" },
        &text[start..end],
        if end < text.len() { "…" } else { "" }
    )
}

fn collect(
    conn: &Connection,
    root: i64,
    columns: &str,
    query: &str,
    phrase: &str,
) -> Result<Vec<(Rank, Hit)>> {
    if !exists(conn) {
        return Ok(Vec::new());
    }
    let mut stmt = conn.prepare(&format!(
        "SELECT {columns},d.text,d.norm,d.confidence
        FROM ocr_fts JOIN (SELECT id,rel AS doc_rel,text,norm,confidence FROM ocr_docs) d
        ON d.id=ocr_fts.rowid JOIN files ON files.rel=d.doc_rel WHERE ocr_fts MATCH ?"
    ))?;
    let mut rows = stmt.query([phrase])?;
    let mut hits = Vec::new();
    while let Some(row) = rows.next()? {
        let norm = row.get_ref(11)?.as_str()?;
        let Some(offset) = norm.find(query) else {
            continue;
        };
        let text = row.get_ref(10)?.as_str()?;
        let mut quality = 60;
        if norm == query {
            quality = 100;
        } else {
            for line in text.lines() {
                let line = normalize(line);
                if line == query {
                    quality = 90;
                    break;
                }
                if line.starts_with(query) {
                    quality = 80
                }
            }
        }
        let rank = Rank {
            quality,
            count: norm.matches(query).take(16).count(),
            confidence: row.get(12)?,
            length: Reverse(norm.chars().count()),
        };
        // Use original spelling where the byte boundary is known. NFKC can change
        // byte counts, so never apply a normalized offset to the source string.
        let excerpt = if let Some(at) = text.find(query) {
            snippet(text, at).replace(['\n', '\r'], " ")
        } else {
            snippet(norm, offset)
        };
        hits.push((
            rank,
            Hit {
                item: map_image(row, root)?,
                matched: Matched::Ocr,
                snippet: Some(excerpt),
            },
        ));
    }
    Ok(hits)
}

pub fn search(roots: &[(i64, PathBuf)], query: &str, enabled: bool) -> Result<Vec<Hit>> {
    let needle = if enabled && !query.contains(['*', '?']) {
        normalize(query)
    } else {
        String::new()
    };
    let use_text =
        needle.chars().any(char::is_alphanumeric) && needle.chars().count() <= TEXT_LIMIT;
    let phrase = if use_text {
        format!("\"{}\"", tokens(&needle))
    } else {
        String::new()
    };
    let mut text = Vec::new();
    let names = search_with(roots, query, |conn, root, cols| {
        if use_text {
            // An old or broken optional index must not hide filename results.
            if let Ok(rows) = collect(conn, root, cols, &needle, &phrase) {
                text.extend(rows)
            }
        }
    })?;
    text.sort_by_cached_key(|(rank, hit)| {
        let i = &hit.item;
        (
            Reverse(*rank),
            i.name.to_lowercase(),
            i.rel.to_lowercase(),
            i.root_id,
        )
    });
    let mut merged: Vec<_> = text.into_iter().map(|(_, hit)| hit).collect();
    let mut positions: HashMap<_, _> = merged
        .iter()
        .enumerate()
        .map(|(i, h)| ((h.item.root_id, h.item.rel.clone()), i))
        .collect();
    for item in names {
        if !positions.is_empty() {
            if let Some(i) = positions.remove(&(item.root_id, item.rel.clone())) {
                merged[i].matched = Matched::Both;
                continue;
            }
        }
        merged.push(Hit {
            item,
            matched: Matched::Filename,
            snippet: None,
        });
    }
    Ok(merged)
}

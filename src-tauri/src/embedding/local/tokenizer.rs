use std::collections::HashMap;
use std::fs;
use std::path::Path;

use serde::Deserialize;

use crate::embedding::local::LocalTokenizerSpec;

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Tokenized {
    pub input_ids: Vec<i64>,
    pub attention_mask: Vec<i64>,
    pub token_type_ids: Vec<i64>,
}

pub struct BertTokenizer {
    vocab: HashMap<String, i64>,
    max_tokens: usize,
    lowercase: bool,
    pad_id: i64,
    unk_id: i64,
    cls_id: i64,
    sep_id: i64,
}

impl BertTokenizer {
    pub fn load(dir: &Path, spec: &LocalTokenizerSpec) -> Result<Self, String> {
        if spec.kind != "bert-vocab" {
            return Err("unsupportedTokenizer".into());
        }
        if spec.max_tokens < 2 || spec.max_tokens > 512 {
            return Err("invalidMaxTokens".into());
        }
        let path = dir.join(&spec.vocab);
        let text = fs::read_to_string(&path).map_err(|_| "vocabReadFailed".to_string())?;
        let mut vocab = HashMap::new();
        for (index, line) in text.lines().enumerate() {
            let token = line.trim_end_matches(['\r', '\n']);
            if token.is_empty() {
                continue;
            }
            vocab.entry(token.to_string()).or_insert(index as i64);
        }
        let lookup = |token: &str| -> Result<i64, String> {
            vocab
                .get(token)
                .copied()
                .ok_or_else(|| format!("missingSpecialToken:{token}"))
        };
        let pad_id = lookup("[PAD]")?;
        let unk_id = lookup("[UNK]")?;
        let cls_id = lookup("[CLS]")?;
        let sep_id = lookup("[SEP]")?;
        Ok(Self {
            vocab,
            max_tokens: spec.max_tokens,
            lowercase: spec.lowercase,
            pad_id,
            unk_id,
            cls_id,
            sep_id,
        })
    }

    pub fn tokenize(&self, text: &str) -> Tokenized {
        let mut tokens = Vec::new();
        for word in basic_tokenize(text, self.lowercase) {
            self.wordpiece(&word, &mut tokens);
            if tokens.len() >= self.max_tokens.saturating_sub(2) {
                break;
            }
        }
        tokens.truncate(self.max_tokens.saturating_sub(2));
        let mut input_ids = vec![self.pad_id; self.max_tokens];
        let mut attention_mask = vec![0i64; self.max_tokens];
        let token_type_ids = vec![0i64; self.max_tokens];
        input_ids[0] = self.cls_id;
        attention_mask[0] = 1;
        let mut pos = 1usize;
        for id in tokens {
            if pos >= self.max_tokens - 1 {
                break;
            }
            input_ids[pos] = id;
            attention_mask[pos] = 1;
            pos += 1;
        }
        input_ids[pos] = self.sep_id;
        attention_mask[pos] = 1;
        Tokenized {
            input_ids,
            attention_mask,
            token_type_ids,
        }
    }

    fn wordpiece(&self, word: &str, out: &mut Vec<i64>) {
        let chars: Vec<char> = word.chars().collect();
        if chars.is_empty() {
            return;
        }
        let mut start = 0usize;
        while start < chars.len() {
            let mut end = chars.len();
            let mut found = None;
            while start < end {
                let piece: String = chars[start..end].iter().collect();
                let candidate = if start == 0 {
                    piece
                } else {
                    format!("##{piece}")
                };
                if let Some(&id) = self.vocab.get(&candidate) {
                    found = Some((id, end));
                    break;
                }
                end -= 1;
            }
            match found {
                Some((id, next)) => {
                    out.push(id);
                    start = next;
                }
                None => {
                    out.push(self.unk_id);
                    break;
                }
            }
        }
    }
}

fn is_cjk(ch: char) -> bool {
    matches!(
        ch as u32,
        0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0x20000..=0x2A6DF
            | 0x2A700..=0x2B73F
            | 0x2B740..=0x2B81F
            | 0x2B820..=0x2CEAF
            | 0xF900..=0xFAFF
            | 0x2F800..=0x2FA1F
    )
}

fn is_punctuation(ch: char) -> bool {
    if ch.is_ascii_punctuation() {
        return true;
    }
    let code = ch as u32;
    matches!(
        code,
        0x2000..=0x206F | 0x2E00..=0x2E7F | 0x3000..=0x303F | 0xFF00..=0xFF0F | 0xFF1A..=0xFF20 | 0xFF3B..=0xFF40 | 0xFF5B..=0xFF65
    )
}

fn is_control(ch: char) -> bool {
    ch == '\t' || ch == '\n' || ch == '\r' || (ch.is_control() && !ch.is_whitespace())
}

fn basic_tokenize(text: &str, lowercase: bool) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let flush = |current: &mut String, tokens: &mut Vec<String>| {
        if !current.is_empty() {
            tokens.push(std::mem::take(current));
        }
    };
    for ch in text.chars() {
        if ch == '\0' || ch == '\u{FFFD}' {
            continue;
        }
        if is_control(ch) {
            continue;
        }
        if ch.is_whitespace() {
            flush(&mut current, &mut tokens);
            continue;
        }
        let mut normalized = String::new();
        if lowercase {
            for lc in ch.to_lowercase() {
                normalized.push(lc);
            }
        } else {
            normalized.push(ch);
        }
        for c in normalized.chars() {
            if c.is_whitespace() {
                flush(&mut current, &mut tokens);
            } else if is_punctuation(c) || is_cjk(c) {
                flush(&mut current, &mut tokens);
                tokens.push(c.to_string());
            } else {
                current.push(c);
            }
        }
    }
    flush(&mut current, &mut tokens);
    tokens
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokenizer(max_tokens: usize) -> BertTokenizer {
        let dir = tempfile::tempdir().unwrap();
        let vocab = [
            "[PAD]", "[UNK]", "[CLS]", "[SEP]", "[MASK]", "hello", "world", ",", "!", "你", "好",
            "##ing", "test",
        ]
        .join("\n");
        let spec = LocalTokenizerSpec {
            kind: "bert-vocab".into(),
            vocab: "vocab.txt".into(),
            max_tokens,
            lowercase: true,
            dtype: "int64".into(),
        };
        fs::write(dir.path().join("vocab.txt"), vocab).unwrap();
        let tok = BertTokenizer::load(dir.path(), &spec).unwrap();
        // Keep tempdir alive by leaking? No, tokenizer owns vocab in memory.
        drop(dir);
        tok
    }

    #[test]
    fn tokenizes_words_punctuation_cjk_and_unknown() {
        let tok = tokenizer(16);
        let out = tok.tokenize("Hello, 你好 world! testing");
        assert_eq!(out.input_ids.len(), 16);
        assert_eq!(out.input_ids[0], 2); // [CLS]
                                         // hello , 你 好 world ! test ##ing [SEP] -> truncated/padded
        assert_eq!(&out.input_ids[1..9], &[5, 7, 9, 10, 6, 8, 12, 11]);
        assert!(out.attention_mask[..10].iter().all(|&v| v == 1));
        assert_eq!(out.attention_mask[10], 0);
        assert_eq!(out.input_ids[9], 3); // [SEP]
        assert_eq!(out.input_ids[10], 0); // [PAD]
        assert_eq!(out.token_type_ids, vec![0; 16]);
    }

    #[test]
    fn truncates_to_max_tokens_and_rejects_missing_specials() {
        let tok = tokenizer(6);
        let out = tok.tokenize("hello world hello world");
        assert_eq!(out.input_ids.len(), 6);
        assert_eq!(out.input_ids[0], 2);
        assert_eq!(out.input_ids[5], 3);
        assert_eq!(out.attention_mask, vec![1, 1, 1, 1, 1, 1]);

        let dir = tempfile::tempdir().unwrap();
        let spec = LocalTokenizerSpec {
            kind: "bert-vocab".into(),
            vocab: "vocab.txt".into(),
            max_tokens: 8,
            lowercase: true,
            dtype: "int64".into(),
        };
        fs::write(dir.path().join("vocab.txt"), "a\nb\n").unwrap();
        assert!(BertTokenizer::load(dir.path(), &spec).is_err());
        let bad = LocalTokenizerSpec {
            kind: "bpe".into(),
            ..spec
        };
        assert_eq!(
            BertTokenizer::load(dir.path(), &bad).err().as_deref(),
            Some("unsupportedTokenizer")
        );
    }
}

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use super::index::{self, Recognition};
use super::recognize::{self, Config, Engine, Task};
use super::search::{search, Matched};
use crate::cache::{db::open_job_conn, fingerprint::FileFingerprint};
use rusqlite::{params, Connection};

fn put(conn: &mut Connection, rel: &str, text: &str) {
    conn.execute(
        "INSERT INTO files(rel,name,ext,size,mtime,mtime_ns) VALUES(?1,?1,'png',1,0,1)",
        [rel],
    )
    .unwrap();
    let source = index::Source {
        rel: rel.into(),
        fingerprint: FileFingerprint::from_parts(1, 1),
    };
    let tx = conn.transaction().unwrap();
    assert!(index::store(
        &tx,
        &source,
        "test",
        12,
        &Ok(Recognition {
            text: text.into(),
            confidence: 950
        })
    )
    .unwrap());
    tx.commit().unwrap();
}

#[test]
fn mixed_search_recalls_substrings_ranks_and_deduplicates() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    let mut conn = open_job_conn(a.path()).unwrap();
    index::ensure_schema(&mut conn).unwrap();
    put(&mut conn, "hub.png", "编号 20261228\nGitHub");
    put(&mut conn, "other.png", "ＨＵＢ");
    put(&mut conn, "folder.png", "二维码\n码 A-B");
    let mut legacy = open_job_conn(b.path()).unwrap();
    legacy
        .execute(
            "INSERT INTO files(rel,name,ext,size,mtime) VALUES('hub.png','hub.png','png',1,1)",
            [],
        )
        .unwrap();
    let roots = [(10, a.path().to_owned()), (20, b.path().to_owned())];
    let hits = search(&roots, "hub", true).unwrap();
    assert_eq!(hits.len(), 3);
    assert_eq!(hits[0].matched, Matched::Ocr);
    assert_eq!(hits[1].matched, Matched::Both);
    assert_eq!(hits[2].matched, Matched::Filename);
    assert_eq!(hits[2].item.root_id, 20);
    assert!(!index::exists(&legacy));
    assert_eq!(search(&roots, "hub", false).unwrap().len(), 2);
    assert!(search(&roots, "hub*", true)
        .unwrap()
        .iter()
        .all(|h| h.matched == Matched::Filename));
    for q in ["1228", "二", "二维", "二维码", "码 码", "a-b", "itHu"] {
        assert_eq!(search(&roots, q, true).unwrap().len(), 1, "{q}");
    }
    for q in ["ab", "\" OR 1", "NEAR(", "", "   ", "-"] {
        assert!(search(&roots, q, true).unwrap().is_empty(), "{q}");
    }
    index::ensure_schema(&mut legacy).unwrap();
    conn.execute_batch("DROP TABLE ocr_fts").unwrap();
    assert_eq!(search(&roots, "hub", true).unwrap().len(), 2);
}

#[test]
fn preserves_last_good_document_but_never_reuses_it_after_source_change() {
    let root = tempfile::tempdir().unwrap();
    let mut conn = open_job_conn(root.path()).unwrap();
    index::ensure_schema(&mut conn).unwrap();
    put(&mut conn, "a.png", "hello");
    let roots = [(1, root.path().to_owned())];
    let has = || !search(&roots, "hello", true).unwrap().is_empty();
    let source = index::pending(&conn, "new", false).unwrap().pop().unwrap();
    assert!(index::needs_work(&conn, "new").unwrap());
    assert!(!index::needs_work(&conn, "test").unwrap());
    let tx = conn.transaction().unwrap();
    index::store(&tx, &source, "new", 13, &Err("offline".into())).unwrap();
    tx.commit().unwrap();
    assert!(has());
    assert_eq!(index::stats(root.path(), "new").unwrap().failed, 1);
    assert!(index::pending(&conn, "new", false).unwrap().is_empty());
    conn.execute_batch("UPDATE files SET size=size,mtime_ns=mtime_ns,thumb_state='pending'")
        .unwrap();
    assert!(has());
    conn.execute_batch("BEGIN; DELETE FROM files; ROLLBACK;")
        .unwrap();
    assert!(has());
    conn.execute_batch("UPDATE files SET mtime_ns=2").unwrap();
    assert!(!has());
    let tx = conn.transaction().unwrap();
    assert!(!index::store(
        &tx,
        &source,
        "new",
        14,
        &Ok(Recognition {
            text: "hello".into(),
            confidence: 800
        })
    )
    .unwrap());
    tx.commit().unwrap();
    conn.execute_batch("DELETE FROM files").unwrap();
    put(&mut conn, "a.png", "replacement");
    assert!(!has());
    conn.execute_batch("DELETE FROM files").unwrap();
    assert_eq!(
        conn.query_row("SELECT count(*) FROM ocr_fts", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
}

fn insert_image(conn: &Connection, root: &Path, name: &str) {
    let fp = FileFingerprint::from_metadata(&root.join(name).metadata().unwrap());
    conn.execute(
        "INSERT INTO files(rel,name,ext,size,mtime,mtime_ns) VALUES(?1,?1,'png',?2,?3,?4)",
        params![name, fp.size as i64, fp.mtime_ms(), fp.mtime_ns],
    )
    .unwrap();
}

struct Fake<'a>(&'a AtomicBool);
impl Engine for Fake<'_> {
    fn lines(&self, image: &image::DynamicImage) -> anyhow::Result<Vec<(String, f32)>> {
        self.0.store(true, Ordering::Release);
        assert_eq!(image.to_rgba8().get_pixel(0, 0).0, [255; 4]);
        Ok(vec![("OK".into(), 0.9), ("noise".into(), 0.1)])
    }
}

#[test]
fn cancelled_same_profile_rebuild_resumes_and_empty_replaces_text() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path();
    let mut conn = open_job_conn(path).unwrap();
    for name in ["a.png", "b.png"] {
        image::RgbaImage::new(20, 20).save(path.join(name)).unwrap();
        insert_image(&conn, path, name);
    }
    let cancel = AtomicBool::new(false);
    let other = AtomicBool::new(false);
    let config = Config {
        threshold: 50,
        threads: 1,
        memory_mb: 64,
    };
    let mut task = Task {
        config: &config,
        root: path,
        cancel: &cancel,
        rebuild: false,
    };
    let c = task.run(&mut conn, &Fake(&other), |_| {}).unwrap();
    assert_eq!((c.total, c.found), (2, 2));
    assert_eq!(index::document(path, "a.png").unwrap().unwrap().text, "OK");
    assert_eq!(task.run(&mut conn, &Fake(&other), |_| {}).unwrap().total, 0);
    task.rebuild = true;
    assert_eq!(
        task.run(&mut conn, &Fake(&cancel), |_| {})
            .unwrap()
            .processed,
        1
    );
    assert_eq!(index::stats(path, &config.profile()).unwrap().with_text, 2);
    cancel.store(false, Ordering::Release);
    task.rebuild = false;
    assert_eq!(task.run(&mut conn, &Fake(&other), |_| {}).unwrap().total, 1);
    let strict = Config {
        threshold: 95,
        ..config
    };
    task.config = &strict;
    assert_eq!(task.run(&mut conn, &Fake(&other), |_| {}).unwrap().found, 0);
    assert_eq!(index::stats(path, &strict.profile()).unwrap().recognized, 2);
    assert!(index::document(path, "a.png").unwrap().is_none());
    index::clear(&mut conn).unwrap();
    assert_eq!(index::stats(path, "").unwrap().pending, 2);
    assert!(!index::exists(&conn));
}

#[test]
#[ignore = "requires verified PP-OCRv5 pack and a fixture with 图片文字搜索, GitHub and 20261228"]
fn real_ocr_roundtrip() {
    let pack = std::env::var("IMAGIN_OCR_PACK").unwrap();
    let image = std::env::var("IMAGIN_OCR_FIXTURE").unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    std::fs::copy(image, root.join("a.png")).unwrap();
    let mut conn = open_job_conn(root).unwrap();
    insert_image(&conn, root, "a.png");
    let config = Config {
        threshold: 50,
        threads: 2,
        memory_mb: 128,
    };
    let engine = recognize::engine(Path::new(&pack), &config).unwrap();
    let task = Task {
        config: &config,
        root,
        cancel: &AtomicBool::new(false),
        rebuild: false,
    };
    let c = task.run(&mut conn, &engine, |_| {}).unwrap();
    assert_eq!(c.found, 1);
    let doc = index::document(root, "a.png").unwrap().unwrap();
    println!("{}", doc.text);
    for q in ["hub", "1228", "文字"] {
        assert_eq!(
            search(&[(1, root.to_owned())], q, true).unwrap().len(),
            1,
            "{q}"
        );
    }
}

#[test]
fn codepoint_phrases_match_normalized_substring_reference() {
    let root = tempfile::tempdir().unwrap();
    let mut conn = open_job_conn(root.path()).unwrap();
    index::ensure_schema(&mut conn).unwrap();
    let rows = [
        "咖啡 CafE\u{301}",
        "ＰＰＯＣＲ７",
        "二 维 码",
        "二维码",
        "İstanbul 2026",
        "And \"OR\" - NEAR",
        "きょう東京へ",
        "서울 지하철",
        "hello\n  World",
        "👩‍💻 写代码",
        "c++17",
        "C#",
        "ß ﬁle",
        "ＡＢ１２３😀",
        "猫🐾🐾狗",
    ];
    let mut queries = std::collections::HashSet::new();
    for (i, text) in rows.iter().enumerate() {
        put(&mut conn, &format!("fixture{i}.png"), text);
        let chars: Vec<_> = index::normalize(text).chars().collect();
        for i in 0..chars.len() {
            for j in i + 1..=chars.len() {
                let term = chars[i..j].iter().collect::<String>().trim().to_owned();
                if term.chars().any(char::is_alphanumeric) {
                    queries.insert(term);
                }
            }
        }
    }
    let roots = [(1, root.path().to_owned())];
    for q in queries {
        let mut actual = search(&roots, &q, true)
            .unwrap()
            .into_iter()
            .filter(|h| h.matched != Matched::Filename)
            .map(|h| h.item.rel)
            .collect::<Vec<_>>();
        let mut expected = rows
            .iter()
            .enumerate()
            .filter(|(_, s)| index::normalize(s).contains(&q))
            .map(|(i, _)| format!("fixture{i}.png"))
            .collect::<Vec<_>>();
        actual.sort();
        expected.sort();
        assert_eq!(actual, expected, "{q}");
    }
}

#[test]
fn corrupt_images_do_not_interrupt_the_next_file() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mut conn = open_job_conn(root).unwrap();
    std::fs::write(root.join("a.png"), b"broken").unwrap();
    image::RgbaImage::new(16, 16)
        .save(root.join("b.png"))
        .unwrap();
    for name in ["a.png", "b.png"] {
        insert_image(&conn, root, name);
    }
    let config = Config {
        threshold: 50,
        threads: 1,
        memory_mb: 64,
    };
    let task = Task {
        config: &config,
        root,
        cancel: &AtomicBool::new(false),
        rebuild: false,
    };
    let c = task
        .run(&mut conn, &Fake(&AtomicBool::new(false)), |_| {})
        .unwrap();
    assert_eq!((c.processed, c.failed, c.found), (2, 1, 1));
    assert_eq!(index::stats(root, &config.profile()).unwrap().pending, 0);
}

#[test]
#[ignore = "manual synthetic index benchmark, no models or images required"]
fn benchmark_ocr_100k() {
    let dir = tempfile::tempdir().unwrap();
    let mut conn = open_job_conn(dir.path()).unwrap();
    index::ensure_schema(&mut conn).unwrap();
    let start = std::time::Instant::now();
    for page in 0..100 {
        let tx = conn.transaction().unwrap();
        for n in page * 1000..(page + 1) * 1000 {
            let rel = format!("photo{n:05}.png");
            tx.prepare_cached(
                "INSERT INTO files(rel,name,ext,size,mtime,mtime_ns) VALUES(?1,?1,'png',1,0,1)",
            )
            .unwrap()
            .execute([&rel])
            .unwrap();
            let source = index::Source {
                rel,
                fingerprint: FileFingerprint::from_parts(1, 1),
            };
            let text = if n % 10 == 0 {
                format!("订单编号 AB{n:05} GitHub")
            } else {
                format!("图片记录 CD{n:05}")
            };
            index::store(
                &tx,
                &source,
                "test",
                1,
                &Ok(Recognition {
                    text,
                    confidence: 975,
                }),
            )
            .unwrap();
        }
        tx.commit().unwrap();
    }
    println!("Index creation: {:?}", start.elapsed());
    let roots = [(1, dir.path().to_owned())];
    for (q, count) in [
        ("AB01230", 1),
        ("hub", 10000),
        ("订单", 10000),
        ("图", 90000),
        ("missing", 0),
    ] {
        let mut samples = Vec::new();
        for round in 0..6 {
            let start = std::time::Instant::now();
            let hits = search(&roots, q, true).unwrap();
            assert_eq!(hits.len(), count);
            if round > 0 {
                samples.push(start.elapsed())
            }
        }
        samples.sort();
        println!("{q} ({count} hits) median {:?}", samples[2]);
    }
}

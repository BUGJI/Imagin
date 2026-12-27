use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use imagin_lib::cache::db;
use rusqlite::functions::FunctionFlags;
use rusqlite::params;

fn arg_value(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|arg| arg == name)
        .and_then(|idx| args.get(idx + 1).cloned())
}

fn percentile(samples: &mut [f64], p: f64) -> f64 {
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap());
    if samples.is_empty() {
        return 0.0;
    }
    let index = ((samples.len() - 1) as f64 * p).round() as usize;
    samples[index]
}

fn measure<F: FnMut()>(runs: usize, mut operation: F) -> (f64, f64, f64) {
    // 预热一次，避免首次打开/缓存初始化影响基线
    operation();
    let mut samples = Vec::with_capacity(runs);
    for _ in 0..runs {
        let started = Instant::now();
        operation();
        samples.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    let avg = samples.iter().sum::<f64>() / samples.len() as f64;
    let p50 = percentile(&mut samples, 0.5);
    let p95 = percentile(&mut samples, 0.95);
    (avg, p50, p95)
}

fn explain_plan(root: &std::path::Path, label: &str, sql: &str, params: &[&dyn rusqlite::ToSql]) {
    println!("\n### {label}\n```sql\n{sql}\n```");
    let Some(conn) = db::open_readonly(root) else {
        println!("(无法打开缓存数据库)");
        return;
    };
    // EXPLAIN 只编译语句，不执行谓词。计时仍调用真实的 search_images。
    conn.create_scalar_function("imagin_match", 1, FunctionFlags::SQLITE_UTF8, |_| Ok(true))
        .unwrap();
    let mut stmt = conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
    let rows = stmt
        .query_map(params, |row| {
            let detail: String = row.get(3)?;
            Ok(detail)
        })
        .unwrap();
    for row in rows {
        println!("- {}", row.unwrap());
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let file_count: usize = arg_value(&args, "--files")
        .and_then(|v| v.parse().ok())
        .unwrap_or(50_000);
    let runs: usize = arg_value(&args, "--runs")
        .and_then(|v| v.parse().ok())
        .unwrap_or(5);
    let dir_count: usize = 200usize.min(file_count.max(1));

    let temp = tempfile::tempdir().unwrap();
    let root: PathBuf = temp.path().to_path_buf();
    {
        let mut conn = db::open_job_conn(&root).unwrap();
        let tx = conn.transaction().unwrap();
        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO files (rel, name, ext, size, mtime, mtime_ns, width, height,
                        thumb_state, thumb_cache_state, thumb_width, thumb_height, thumb_bytes,
                        thumb_error, updated_at)
                     VALUES (?1, ?2, 'jpg', ?3, ?4, ?5, 4000, 3000,
                        'ok', 'valid', 512, 384, 40960, NULL, ?6)",
                )
                .unwrap();
            let names = ["cat", "catalog", "dog", "landscape", "photo", "my-cat"];
            for i in 0..file_count {
                let dir = i % dir_count;
                let sub = (i / dir_count) % 10;
                let base = names[i % names.len()];
                let name = format!("{base}-{i:06}.jpg");
                let rel = format!("dir-{dir:03}/sub-{sub}/{name}");
                let size = 200_000 + (i as i64 % 5_000_000);
                let mtime_ms = 1_700_000_000_000 + i as i64;
                let mtime_ns = mtime_ms * 1_000_000 + (i as i64 % 1000);
                let updated_at = 1_700_000_000_000 + (i as i64 % 1000);
                stmt.execute(params![rel, name, size, mtime_ms, mtime_ns, updated_at])
                    .unwrap();
            }
        }
        tx.commit().unwrap();
    }

    println!("# Imagin SQLite 查询基线");
    println!(
        "\n- 平台：{} / {}",
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    println!("- 数据规模：{file_count} 条索引，{dir_count} 个一级目录，10 个子目录/一级目录");
    println!("- 采样：预热 1 次后重复 {runs} 次");
    println!(
        "- 文件大小：{:.1} KB",
        fs::metadata(db::cache_db_path(&root)).unwrap().len() as f64 / 1024.0
    );

    let full_columns = "rel, name, ext, size, mtime, width, height,
        (thumb_state = 'ok' AND thumb_cache_state IN ('valid', 'unknown')),
        CASE WHEN thumb_state = 'ok' AND thumb_cache_state IN ('valid', 'unknown')
             THEN updated_at ELSE 0 END, mtime_ns";
    explain_plan(
        &root,
        "目录列表（按文件夹过滤）",
        &format!(
            "SELECT {full_columns} FROM files
             WHERE rel >= ?1 || '/' AND rel < ?1 || '0'
             ORDER BY rel COLLATE NOCASE ASC, rel ASC"
        ),
        &[&"dir-001/sub-1"],
    );
    explain_plan(
        &root,
        "全局搜索（扫描名称并在读取图片列前过滤）",
        &format!("SELECT {full_columns} FROM files WHERE imagin_match(name)"),
        &[],
    );
    explain_plan(
        &root,
        "文件夹列表（逐行统计目录前缀）",
        "SELECT rel FROM files",
        &[],
    );

    println!("\n## 延迟基线（毫秒）");
    println!("| 场景 | 平均 | P50 | P95 | 结果数 |");
    println!("| --- | ---: | ---: | ---: | ---: |");

    let folder = "dir-001/sub-1";
    let folder_len = db::list_images(&root, 1, folder).unwrap().len();
    let (avg, p50, p95) = measure(runs, || {
        let _ = db::list_images(&root, 1, folder).unwrap();
    });
    println!("| 目录列表（单文件夹） | {avg:.3} | {p50:.3} | {p95:.3} | {folder_len} |");

    let all_len = db::list_images(&root, 1, "").unwrap().len();
    let (avg, p50, p95) = measure(runs, || {
        let _ = db::list_images(&root, 1, "").unwrap();
    });
    println!("| 目录列表（根目录全部） | {avg:.3} | {p50:.3} | {p95:.3} | {all_len} |");

    let roots = vec![(1, root.clone())];
    for query in ["不存在的文件", "cat-000000.jpg", "*-00000?.jpg"] {
        let hits = db::search_images(&roots, query).unwrap().len();
        let (avg, p50, p95) = measure(runs, || {
            let _ = db::search_images(&roots, query).unwrap();
        });
        println!("| 全局搜索 `{query}` | {avg:.3} | {p50:.3} | {p95:.3} | {hits} |");
    }

    let selected: Vec<_> = db::list_images(&root, 1, "")
        .unwrap()
        .into_iter()
        .step_by(20)
        .map(|item| item.rel)
        .collect();
    let (avg, p50, p95) = measure(runs, || {
        let _ = db::list_images_by_rels(&root, 1, &selected).unwrap();
    });
    let hits = selected.len();
    println!("| 收藏 / 标签列表 | {avg:.3} | {p50:.3} | {p95:.3} | {hits} |");

    let search_len = db::search_images(&roots, "cat").unwrap().len();
    let (avg, p50, p95) = measure(runs, || {
        let _ = db::search_images(&roots, "cat").unwrap();
    });
    println!("| 全局搜索 `cat` | {avg:.3} | {p50:.3} | {p95:.3} | {search_len} |");

    let wildcard_len = db::search_images(&roots, "my-cat*").unwrap().len();
    let (avg, p50, p95) = measure(runs, || {
        let _ = db::search_images(&roots, "my-cat*").unwrap();
    });
    println!("| 全局通配搜索 `my-cat*` | {avg:.3} | {p50:.3} | {p95:.3} | {wildcard_len} |");

    let folder_count = db::list_folders(&root).unwrap().len();
    let (avg, p50, p95) = measure(runs, || {
        let _ = db::list_folders(&root).unwrap();
    });
    println!("| 文件夹列表 | {avg:.3} | {p50:.3} | {p95:.3} | {folder_count} |");
}

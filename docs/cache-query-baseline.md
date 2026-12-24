# 缓存 SQLite 查询基线（Issue #16）

在未做任何索引/查询改写或 FTS5 语义变更之前，先用可重复运行的基准脚本采集基线。

## 复现命令

```powershell
cargo run --release --manifest-path src-tauri/Cargo.toml --example bench_cache_queries -- --files 50000 --runs 5
```

脚本会创建临时缓存数据库，写入指定数量的图片索引（默认 50,000 条，200 个一级目录、10 个子目录），
输出 `EXPLAIN QUERY PLAN` 与平均/P50/P95 延迟（毫秒），运行结束后删除临时目录。

## 采集环境与数据集

- 平台：Windows / x86_64，release profile
- 索引规模：50,000 条
- 目录结构：200 个一级目录 × 10 个子目录（共 2,200 个文件夹），每目录约 25 张图片
- 文件名包含 `cat` / `catalog` / `my-cat` / `dog` / `landscape` / `photo` 等用于搜索
- 缓存数据库大小约 8.1 MB
- 预热 1 次，正式采样 5 次

## 查询计划基线

### 目录列表（按文件夹过滤）

```sql
SELECT rel, name, ext, size, mtime, width, height,
       (thumb_state = 'ok' AND thumb_cache_state IN ('valid', 'unknown')),
       CASE WHEN thumb_state = 'ok' AND thumb_cache_state IN ('valid', 'unknown')
            THEN updated_at ELSE 0 END
FROM files
WHERE (?1 = '' OR substr(rel, 1, length(?1) + 1) = ?1 || '/')
ORDER BY rel COLLATE NOCASE ASC, rel ASC
```

计划：

```text
SCAN files
USE TEMP B-TREE FOR ORDER BY
```

### 全局搜索（当前为全表读取后在 Rust 侧过滤/排序）

```sql
SELECT rel, name, ext, size, mtime, width, height,
       (thumb_state = 'ok' AND thumb_cache_state IN ('valid', 'unknown')),
       CASE WHEN thumb_state = 'ok' AND thumb_cache_state IN ('valid', 'unknown')
            THEN updated_at ELSE 0 END
FROM files
```

计划：

```text
SCAN files
```

### 文件夹列表（当前为全表读取后在 Rust 侧聚合）

```sql
SELECT rel FROM files
```

计划：

```text
SCAN files USING COVERING INDEX sqlite_autoindex_files_1
```

## 延迟基线（毫秒）

| 场景 | 平均 | P50 | P95 | 结果数 |
| --- | ---: | ---: | ---: | ---: |
| 目录列表（单文件夹） | 13.497 | 13.426 | 14.062 | 25 |
| 目录列表（根目录全部） | 87.513 | 81.092 | 120.705 | 50000 |
| 全局搜索 `cat` | 59.196 | 57.814 | 77.040 | 25001 |
| 全局通配搜索 `my-cat*` | 55.801 | 57.856 | 61.035 | 8333 |
| 文件夹列表 | 21.793 | 19.968 | 25.741 | 2200 |

## 观察与后续优化方向

- 按文件夹过滤使用 `substr(...)` 表达式，当前计划为全表 `SCAN files` + 临时 B-Tree 排序；可考虑新增
  生成列/目录列并建索引，或改为基于 `rel` 前缀范围的条件（需验证排序与大小写语义一致）。
- 全局搜索和文件夹列表都把全表读入 Rust 后再过滤/聚合；此前先保持行为不变，后续可评估 SQL 聚合 /
  FTS5 或分页方案，并对照本基线验证收益及搜索语义变化。
- 本次仅建立基线测量与可复现 fixture，未实施上述优化，避免在缺少基线的情况下改变查询结果。

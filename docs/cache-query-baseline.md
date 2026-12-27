# 缓存 SQLite 查询基线（Issue #16）

下方保留改写前的 Windows 查询基线。最新脚本使用文末的目录范围查询，全局搜索与目录树聚合逻辑未变。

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

## 原版查询计划基线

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

### 全局搜索（全表读取后在 Rust 侧过滤/排序）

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

## 子目录范围查询

根目录仍返回全部记录。子目录使用现有的 `files.rel` 主键索引，筛选条件如下。

```sql
WHERE rel >= ?1 || '/' AND rel < ?1 || '0'
ORDER BY rel COLLATE NOCASE ASC, rel ASC
```

在主键的 BINARY 排序下，`/` 和 `0` 相邻。这个半开区间只匹配以目录名及斜杠开头的相对路径，
保留大小写和通配符字面含义。查询计划使用 `SEARCH files USING INDEX sqlite_autoindex_files_1`，
仅对匹配的记录做临时排序。无需迁移数据库或重建缓存。

同机对照使用 WSL2 Ubuntu 24.04 x86_64、Rust 1.92 release、rusqlite 0.44 自带 SQLite。
独立编译原版和新版的数据库模块与上述基准程序，分别预热一次、采样 31 次。
从 50,000 条记录中查询 `dir-001/sub-1`，两版都返回 25 张图片。

| 版本 | 平均耗时（毫秒） | P50 | P95 |
| --- | ---: | ---: | ---: |
| 原版 3cf8842 | 5.659 | 5.344 | 7.378 |
| 范围查询 | 0.187 | 0.170 | 0.304 |

这里测量的是 `list_images`，包括数据库读取和构建返回列表。未计入前端通信、布局和图片解码。
目录占全库的比例越大，范围查询能省去的工作越少。全局搜索和目录树仍需扫描全表，建议单独测量。

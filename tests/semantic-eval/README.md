# 语义搜索验收数据集

本目录提供一套可离线复核的语义搜图验收数据集，用于比较本地模型、远端 API 模型以及
叠加 Reranker 后的检索质量，并为按模型校准相似度阈值提供依据（Issue #36 / #40）。

## 内容

- `manifest.json`：62 张来自 Wikimedia Commons 的图片元数据，覆盖 20 个主题
  （水果、动物、食物、交通工具、建筑、自然风景等）。每张图片记录原始页面、
  作者、许可证及许可证链接，全部为 CC0、公有领域或 CC BY / CC BY-SA 等自由许可证；
  同时记录文件 sha256、尺寸与下载地址。
- `queries.json`：36 条中文查询（30 条 match + 6 条 no_match），覆盖单主体、
  多主体、场景、颜色、相似干扰项、多图相关和无匹配场景。每个主题图片都在查询中被
  引用（相关图或干扰项），`validate` 会检查这一点。
- `download.mjs`：从 `downloadUrl` 下载图片并逐个校验 sha256。图片文件本身不提交到
  版本库，`images/` 已在 `.gitignore` 中忽略。
- `BASELINE.md`：记录评测协议、指标定义与当前可用基线；真实模型实测结果在取得
  本地模型或远端授权后按同一协议补充。

## 下载与校验

```bash
node tests/semantic-eval/download.mjs
cargo run --manifest-path src-tauri/Cargo.toml --bin semantic_eval -- \
  validate --dataset tests/semantic-eval --verify-files
```

`validate` 会检查：图片数量 50–100、查询数量 25–40、许可证白名单、sha256 格式、
文件存在与内容一致、查询引用的图片存在、至少存在多图相关查询与干扰项、同时包含
match 与 no_match 查询、所有图片至少被查询引用一次。

## 评测指标

`semantic_eval score` 读取应用导出的预测结果（`PredictionFile`），输出 JSON 与
Markdown 报告，指标包括：

- **Recall@10**：match 查询前 10 个结果中命中相关图片的比例（相关图片不足 10 张时按
  相关图片总数计）。
- **nDCG@10**：带相关性等级（grade 1/2）的前 10 名排序质量。
- **无匹配误报率（No-match FPR）**：no_match 查询在阈值过滤后仍返回结果的比例。
- **阈值保留率**：match 查询在阈值过滤后仍至少保留一个相关结果的比例。
- **搜索耗时**：从预测文件读取每次查询延迟，报告均值 / p50 / p95 / 最大值。
- **建库耗时与索引存储开销**：从运行元数据读取，计算每张图片平均索引字节数。
- 报告按 run 并列本地 / 远端 / 远端+Reranker 的结果，可按回归门槛返回非零退出码。

## 阈值校准与质量验证

```bash
cargo run --manifest-path src-tauri/Cargo.toml --bin semantic_eval -- \
  calibrate --dataset tests/semantic-eval \
  --predictions tests/semantic-eval/results/remote.json --output /tmp/calibration.json
```

`calibrate` 扫描阈值并对比「仅阈值」与「阈值 + top-1 margin」两种无匹配过滤策略，
优先推荐更简单的阈值策略。`score --verification-out <file>` 会生成应用
`import_embedding_verification` 命令可导入的质量验证 artifact（包含配置指纹、模型
标识、部署修订、预设版本、数据集版本、推荐阈值与指标摘要）。只有通过该流程记录的
验证才会被标记为「检索质量已验证」；接口连通性测试成功仅记为「接口可用」。

当前默认阈值（`embedding_presets.json`）标注为 `provisional`，待真实模型按本协议
实测后替换为经验证值。复现步骤与协议见 `BASELINE.md`。

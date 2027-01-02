# 语义搜索验收基线协议

## 评测对象

至少覆盖以下三种运行配置，并在同一数据集、同一预测文件格式下对比：

1. 本地模型（`local`）
2. 远端 API 模型（`remote`）
3. 远端模型 + Reranker（`remote+rerank`）

每个运行的元数据包含：`id`、`model`、`deploymentRevision`、`presetVersion`、
`variant`、`indexBuildMs`、`indexStorageBytes`、`indexedImages` 等。预测文件的
`queries[].results` 必须保留阈值过滤前的原始排序与分数，`calibrate` 才能正确扫描阈值。

## 指标体系

| 指标 | 定义 |
| --- | --- |
| Recall@10 | match 查询前 10 个结果中命中相关图片的比例 |
| nDCG@10 | 使用 `grade` 1/2 计算的前 10 名排序质量 |
| No-match FPR | no_match 查询在阈值过滤后仍返回至少一个结果的比例 |
| Match retention | match 查询在阈值过滤后仍保留至少一个结果的比例 |
| 搜索耗时 | 每次查询延迟的均值、p50、p95、max |
| 建库耗时 | 建立图片向量的总耗时 |
| 索引存储开销 | 向量索引占用的字节数与每图平均字节数 |

## 建议回归门槛（初始值）

真实运行建立后可写入 CI 或发布检查：

- `--min-recall 0.70`
- `--min-ndcg 0.60`
- `--max-no-match-fpr 0.10`
- `--max-latency-p95-ms 250`（远端）或 `100`（本地）

阈值需结合真实运行结果调整，并在 PR 中说明。

## 命令示例

```bash
# 1. 校验数据集
cargo run --manifest-path src-tauri/Cargo.toml --bin semantic_eval -- \
  validate --dataset tests/semantic-eval --verify-files

# 2. 对多个运行打分并输出 Markdown 报告
cargo run --manifest-path src-tauri/Cargo.toml --bin semantic_eval -- \
  score --dataset tests/semantic-eval \
  --predictions results/local.json \
  --predictions results/remote.json \
  --predictions results/remote-rerank.json \
  --markdown results/report.md \
  --output results/report.json \
  --min-recall 0.70 --min-ndcg 0.60 \
  --max-no-match-fpr 0.10

# 3. 按模型校准阈值并生成可导入的质量验证 artifact
semantic_eval calibrate --dataset tests/semantic-eval \
  --predictions results/remote.json --output results/calibration.json
semantic_eval score --dataset tests/semantic-eval \
  --predictions results/remote.json \
  --verification-out results/verification.json
```

## 当前状态

仓库当前未内置本地 ONNX 模型，也不包含远端 API Key，因此尚未生成真实运行的预测
文件与经验阈值。`embedding_presets.json` 中的默认阈值标记为 `provisional`，
仅作为初始默认值；取得模型后应按上述协议完成真实评测，将 `source` 更新为校准结果，
并通过应用内「导入质量验证」记录到对应 Profile。

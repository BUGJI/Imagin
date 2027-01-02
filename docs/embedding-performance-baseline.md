# Embedding index benchmark

- generated: 2027-01-02T08:34:41.207Z
- node: v26.15.1 (SQLite 3.54.1)
- dim: 512, codec: f16, repeats: 3 (median)
- coverage/select use the production structural validation SQL (no vector decode).
- recall decodes every vector and scans top-1, representing a cold semantic search.

| images | coverage (ms) | select pending (ms) | recall scan (ms) | vectors/s | cache.db (MB) | max RSS (MB) |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1000 | 1.44 | 1.34 | 8.56 | 116840 | 1.6 | 58.5 |
| 10000 | 34.1 | 36.06 | 107.2 | 93280 | 15.2 | 68.7 |
| 50000 | 176.39 | 185.4 | 562.8 | 88842 | 76.1 | 103.7 |
| 100000 | 359.41 | 377.31 | 1110.33 | 90063 | 152.3 | 136.2 |


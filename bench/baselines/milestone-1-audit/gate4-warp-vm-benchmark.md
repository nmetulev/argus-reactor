# Gate 4: Reproducible Same-Repo Benchmark Report

- **Commit:** `unknown`
- **Timestamp:** 2026-12-22T19:38:55.6128948-08:00
- **Host Hardware:** NVIDIA RTX Spark N1X (6144-core GPU, 20-core CPU) | Microsoft Hyper-V Video | 4 logical CPUs

| Metric | src-gpui | src-reactor |
| --- | ---: | ---: |
| Binary Size (MiB) | 55.34 | 8.48 |
| Self-Contained Size (MiB) | 55.34 | 65.97 |
| Warm TTW Median (ms) | 47 | 126 |
| Warm TTPL Median (ms) | 318 | 382 |
| PrivWS Median (MiB) | 46.95 | 40.24 |
| PrivWS P95 (MiB) | 47.39 | 40.48 |
| PrivWS Soak Drift (MiB) | 1.89 | -0.15 |
| Private Bytes Median (MiB) | 61.23 | 63.08 |
| MEM_PRIVATE Median (MiB) | 55.66 | 57.26 |
| CPU% Median / P95 | 7.53% / 11.78% | 0.58% / 0.97% |
| GPU% Median / P95 | 14.91% / 19.99% | 0.15% / 0.23% |
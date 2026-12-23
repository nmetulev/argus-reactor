# Gate 4: Reproducible Same-Repo Benchmark Report

- **Commit:** `unknown`
- **Timestamp:** 2026-12-22T21:47:58.0385368-08:00
- **Host Hardware:** NVIDIA RTX Spark N1X (6144-core GPU, 20-core CPU) | Microsoft Hyper-V Video | 4 logical CPUs

| Metric | src-gpui | src-reactor |
| --- | ---: | ---: |
| Binary Size (MiB) | 55.34 | 10.7 |
| Self-Contained Size (MiB) | 55.34 | 68.19 |
| Warm TTW Median (ms) | 50 | 96 |
| Warm TTPL Median (ms) | 332 | 354 |
| PrivWS Median (MiB) | 48.12 | 46.57 |
| PrivWS P95 (MiB) | 48.91 | 46.8 |
| PrivWS Soak Drift (MiB) | 3 | 0.55 |
| Private Bytes Median (MiB) | 61.31 | 61.93 |
| MEM_PRIVATE Median (MiB) | 56.24 | 56.12 |
| CPU% Median / P95 | 6.57% / 12.37% | 0.58% / 1.16% |
| GPU% Median / P95 | 14.73% / 17.49% | 0.14% / 0.17% |
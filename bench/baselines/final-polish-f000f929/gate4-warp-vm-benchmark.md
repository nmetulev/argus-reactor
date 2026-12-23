# Gate 4: Reproducible Same-Repo Benchmark Report

- **Commit:** `unknown`
- **Timestamp:** 2026-12-23T11:35:50.2773064-08:00
- **Host Hardware:** NVIDIA RTX Spark N1X (6144-core GPU, 20-core CPU) | Microsoft Hyper-V Video | 4 logical CPUs

| Metric | src-gpui | src-reactor |
| --- | ---: | ---: |
| Binary Size (MiB) | 55.34 | 11.37 |
| Self-Contained Size (MiB) | 55.34 | 68.86 |
| Warm TTW Median (ms) | 79 | 110 |
| Warm TTPL Median (ms) | 332 | 367 |
| PrivWS Median (MiB) | 16.09 | 49.65 |
| PrivWS P95 (MiB) | 16.31 | 49.84 |
| PrivWS Soak Drift (MiB) | 0.08 | 0.39 |
| Private Bytes Median (MiB) | 27.59 | 70.63 |
| MEM_PRIVATE Median (MiB) | 22.64 | 64.7 |
| CPU% Median / P95 | 0% / 0.19% | 1.16% / 1.54% |
| GPU% Median / P95 | 0% / 0% | 0.62% / 1.55% |
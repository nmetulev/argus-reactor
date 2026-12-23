# Gate 4: Reproducible Same-Repo Benchmark Report

- **Commit:** `unknown`
- **Timestamp:** 2026-12-22T21:35:57.5164708-08:00
- **Host Hardware:** NVIDIA RTX Spark N1X (6144-core GPU, 20-core CPU) | Microsoft Hyper-V Video | 4 logical CPUs

| Metric | src-gpui | src-reactor |
| --- | ---: | ---: |
| Binary Size (MiB) | 55.34 | 10.62 |
| Self-Contained Size (MiB) | 55.34 | 68.11 |
| Warm TTW Median (ms) | 65 | 94 |
| Warm TTPL Median (ms) | 317 | 359 |
| PrivWS Median (MiB) | 16.09 | 50.67 |
| PrivWS P95 (MiB) | 16.16 | 50.92 |
| PrivWS Soak Drift (MiB) | 0.02 | 0.57 |
| Private Bytes Median (MiB) | 27.54 | 72.29 |
| MEM_PRIVATE Median (MiB) | 22.62 | 66.41 |
| CPU% Median / P95 | 0% / 0% | 0.77% / 1.16% |
| GPU% Median / P95 | 0% / 0% | 0.26% / 0.32% |
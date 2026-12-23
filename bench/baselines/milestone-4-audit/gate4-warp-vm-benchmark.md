# Gate 4: Reproducible Same-Repo Benchmark Report

- **Commit:** `unknown`
- **Timestamp:** 2026-12-22T21:20:54.8294580-08:00
- **Host Hardware:** NVIDIA RTX Spark N1X (6144-core GPU, 20-core CPU) | Microsoft Hyper-V Video | 4 logical CPUs

| Metric | src-gpui | src-reactor |
| --- | ---: | ---: |
| Binary Size (MiB) | 55.34 | 10.53 |
| Self-Contained Size (MiB) | 55.34 | 68.02 |
| Warm TTW Median (ms) | 57 | 112 |
| Warm TTPL Median (ms) | 315 | 389 |
| PrivWS Median (MiB) | 16.04 | 50.99 |
| PrivWS P95 (MiB) | 16.21 | 51.21 |
| PrivWS Soak Drift (MiB) | -0.06 | 0.16 |
| Private Bytes Median (MiB) | 27.43 | 71.62 |
| MEM_PRIVATE Median (MiB) | 22.51 | 65.73 |
| CPU% Median / P95 | 0% / 0.19% | 0.77% / 1.54% |
| GPU% Median / P95 | 0% / 0% | 0.26% / 0.3% |
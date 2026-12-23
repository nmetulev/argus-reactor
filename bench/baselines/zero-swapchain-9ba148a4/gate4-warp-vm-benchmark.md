# Gate 4: Reproducible Same-Repo Benchmark Report

- **Commit:** `unknown`
- **Timestamp:** 2026-12-23T12:27:00.9569588-08:00
- **Host Hardware:** NVIDIA RTX Spark N1X (6144-core GPU, 20-core CPU) | Microsoft Hyper-V Video | 4 logical CPUs

| Metric | src-gpui | src-reactor |
| --- | ---: | ---: |
| Binary Size (MiB) | 55.34 | 11.41 |
| Self-Contained Size (MiB) | 55.34 | 68.91 |
| Warm TTW Median (ms) | 52 | 94 |
| Warm TTPL Median (ms) | 314 | 367 |
| PrivWS Median (MiB) | 16.04 | 55.57 |
| PrivWS P95 (MiB) | 16.21 | 55.95 |
| PrivWS Soak Drift (MiB) | 0.17 | 0.42 |
| Private Bytes Median (MiB) | 27.44 | 78.51 |
| MEM_PRIVATE Median (MiB) | 22.54 | 72.58 |
| CPU% Median / P95 | 0% / 0.19% | 3.48% / 5.03% |
| GPU% Median / P95 | 0% / 0% | 5.92% / 6.27% |
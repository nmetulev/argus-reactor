# Gate 4: Reproducible Same-Repo Benchmark Report

- **Commit:** `unknown`
- **Timestamp:** 2026-12-22T21:04:57.8468110-08:00
- **Host Hardware:** NVIDIA RTX Spark N1X (6144-core GPU, 20-core CPU) | Microsoft Hyper-V Video | 4 logical CPUs

| Metric | src-gpui | src-reactor |
| --- | ---: | ---: |
| Binary Size (MiB) | 55.34 | 9.85 |
| Self-Contained Size (MiB) | 55.34 | 67.34 |
| Warm TTW Median (ms) | 47 | 96 |
| Warm TTPL Median (ms) | 316 | 371 |
| PrivWS Median (MiB) | 16.06 | 50.91 |
| PrivWS P95 (MiB) | 16.09 | 51.13 |
| PrivWS Soak Drift (MiB) | -0.02 | 0.21 |
| Private Bytes Median (MiB) | 27.49 | 72.32 |
| MEM_PRIVATE Median (MiB) | 22.56 | 66.46 |
| CPU% Median / P95 | 0% / 0.39% | 0.97% / 1.36% |
| GPU% Median / P95 | 0% / 0% | 0.28% / 0.38% |
# Gate 4: Reproducible Same-Repo Benchmark Report

- **Commit:** `unknown`
- **Timestamp:** 2026-12-23T11:04:35.0992131-08:00
- **Host Hardware:** NVIDIA RTX Spark N1X (6144-core GPU, 20-core CPU) | Microsoft Hyper-V Video | 4 logical CPUs

| Metric | src-gpui | src-reactor |
| --- | ---: | ---: |
| Binary Size (MiB) | 55.34 | 11.37 |
| Self-Contained Size (MiB) | 55.34 | 68.86 |
| Warm TTW Median (ms) | 59 | 94 |
| Warm TTPL Median (ms) | 319 | 368 |
| PrivWS Median (MiB) | 15.88 | 54.61 |
| PrivWS P95 (MiB) | 15.92 | 54.86 |
| PrivWS Soak Drift (MiB) | -0.04 | 1.73 |
| Private Bytes Median (MiB) | 27.36 | 82.05 |
| MEM_PRIVATE Median (MiB) | 22.4 | 76.07 |
| CPU% Median / P95 | 0% / 0% | 1.37% / 1.94% |
| GPU% Median / P95 | 0% / 0% | 0.77% / 0.99% |
# Gate 4: Reproducible Same-Repo Benchmark Report

- **Commit:** `unknown`
- **Timestamp:** 2026-12-22T20:44:11.2130204-08:00
- **Host Hardware:** NVIDIA RTX Spark N1X (6144-core GPU, 20-core CPU) | Microsoft Hyper-V Video | 4 logical CPUs

| Metric | src-gpui | src-reactor |
| --- | ---: | ---: |
| Binary Size (MiB) | 55.34 | 9.38 |
| Self-Contained Size (MiB) | 55.34 | 66.88 |
| Warm TTW Median (ms) | 62 | 96 |
| Warm TTPL Median (ms) | 333 | 353 |
| PrivWS Median (MiB) | 49.43 | 50.29 |
| PrivWS P95 (MiB) | 50.6 | 50.65 |
| PrivWS Soak Drift (MiB) | 2.14 | 0.25 |
| Private Bytes Median (MiB) | 65.52 | 70.19 |
| MEM_PRIVATE Median (MiB) | 60.36 | 64.36 |
| CPU% Median / P95 | 8.95% / 10.33% | 0.78% / 1.16% |
| GPU% Median / P95 | 14.1% / 15.25% | 0.34% / 1.08% |
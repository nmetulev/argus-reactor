# Gate 4: Reproducible Same-Repo Benchmark Report

- **Commit:** `unknown`
- **Timestamp:** 2026-12-22T23:34:35.9816871-08:00
- **Host Hardware:** NVIDIA RTX Spark N1X (6144-core GPU, 20-core CPU) | Microsoft Hyper-V Video | 4 logical CPUs

| Metric | src-gpui | src-reactor |
| --- | ---: | ---: |
| Binary Size (MiB) | 55.34 | 11.29 |
| Self-Contained Size (MiB) | 55.34 | 68.78 |
| Warm TTW Median (ms) | 49 | 94 |
| Warm TTPL Median (ms) | 302 | 349 |
| PrivWS Median (MiB) | 16.12 | 54.9 |
| PrivWS P95 (MiB) | 16.13 | 55.38 |
| PrivWS Soak Drift (MiB) | -0.09 | -0.34 |
| Private Bytes Median (MiB) | 27.61 | 82.41 |
| MEM_PRIVATE Median (MiB) | 22.64 | 76.14 |
| CPU% Median / P95 | 0% / 0.19% | 1.35% / 2.12% |
| GPU% Median / P95 | 0% / 0% | 0.72% / 0.8% |
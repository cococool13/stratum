# COHENPC reference data

Shown by `stratum watch` and `stratum-gui` when no live capture is available (any non-Windows host,
or Windows before the first probe). Both files are transcribed from `docs/benchmarks.md` at commit `b2345ec`.

- `cohenpc-capture-10s.json`: the 10 second ETW capture, top modules only (the report lists 4 of 12 DPC modules).
  `mean_us` is `total_ms / count`; `p99_us` and `max_us` are the histogram bucket ceiling, which is how
  `stratum_probe::parse_xperf_dpcisr_summary` fills them. `captured_at` is the report's commit time.
- `cohenpc-bench.json`: `stratum bench` on the same machine.

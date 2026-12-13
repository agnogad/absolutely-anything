# `aa fast` (Performance Profiling & Noise-Gated A/B Verification — `fast-anything`)

1. Run `aa fast scan --cmd "<slow_cmd>" --runs 5 --json` to measure baseline median latency and find loop allocations / O(n^2) `.includes()` lookups.
2. Run `aa fast plan --mode auto --json` to compare in-language native fixes vs porting hot paths with `aa port`.
3. Never claim a speedup without `aa fast verify --baseline "<old>" --candidate "<new>" --runs 7`: requires identical BLAKE3 stdout parity AND speedup exceeding timing noise (IQR), else marked `INCONCLUSIVE`.

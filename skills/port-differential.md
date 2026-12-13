# `aa port` (Differential Porting)

1. Rank candidates with `aa port analyze <path>`.
2. Scaffold the target unit with `aa port bridge <unit> --to rust|go`.
3. Record original behavior with `aa port record <unit> --inputs cases.jsonl`.
4. Verify exact + perturbed parity with `aa port gate <unit>`.
5. Never alter `known-diffs.jsonl` without cryptographic review approval.

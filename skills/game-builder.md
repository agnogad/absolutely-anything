# `aa game` (Verified Playable Browser Games)

1. Scaffold with `aa game new <name> --topic "<subject>"`.
2. Keep game rules declarative in `rules.json` and expose `window.__AA_ENV__` (`reset`, `step`, `observe`).
3. Verify boot, zero console errors, non-blank frames, and rule invariants with `aa game verify <dir> --details`.

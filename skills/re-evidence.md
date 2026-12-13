# `aa re` (Evidence-Backed Reverse Engineering)

1. Static commands (`inspect`, `asar`, `expose-gate`) are read-only and never execute targets.
2. Report exact offsets, addresses, symbols, and explicit `limitations[]`.
3. Run `aa re expose-gate <dist>` before shipping web/Electron releases.
4. Use `aa re env-build <session.har>` to build deterministic offline mock sandboxes.

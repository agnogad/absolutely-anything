# `aa video` (Programmatic Video Studio — Remotion & Hyperframes Discipline)

1. Scaffold deterministic frame-driven compositions with `aa video new <name> --title "<title>" --fps 30 --duration 6`.
2. Keep scenes declarative in `composition.json` and expose `window.__AA_VIDEO__.seek(frame)` for deterministic headless frame capture.
3. Preview interactively with `aa video preview <dir> --port 4174`.
4. Verify contract & encoder readiness with `aa video verify <dir> --json` before rendering MP4s with `aa video render`.

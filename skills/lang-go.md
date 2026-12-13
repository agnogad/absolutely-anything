# `aa lang --lang go` (ohmygo workflow)

1. Run `aa lang doctor --lang go --json` on entry.
2. Scaffold or retrofit with `aa lang new` / `aa lang init --lang go`.
3. Never discard errors with `_ = ...` or call `panic()` in library code.
4. Run `aa lang gate --lang go --json` (`gofmt`, `go vet`, `golangci-lint`, `go test -race`, `govulncheck`).

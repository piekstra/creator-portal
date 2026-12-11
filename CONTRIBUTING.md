# Contributing

1. Read AGENTS.md: it lists the rules every change keeps.
2. Branch from `main`.
3. Make the change with its tests. Run `make verify`. On Linux, building
   needs `libdbus-1-dev` and `pkg-config` first.
4. Open a pull request. CI runs the same checks, plus cargo-audit,
   cargo-deny, gitleaks and zizmor.

Fixtures are invented, never captured from a real account. See
`tests/fixtures/README.md`.

A change to what a platform tool prints belongs in that tool and in the
`social/v1` profile ([cli-common](https://github.com/piekstra/cli-common)),
not in a portal-side workaround.

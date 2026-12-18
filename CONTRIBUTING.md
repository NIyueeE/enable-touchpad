# Contributing

This repository runs a layered check pipeline. Keep it green.

## Setup

```bash
just setup        # activate git hooks, install cargo tools + pnpm dependencies
just check        # run the local hooks (pre-commit + pre-push)
just verify       # deterministic CI/release gates (no network audit)
```

Setup needs Rust stable, Node.js 22.12+, and pnpm 11 (`corepack enable pnpm`
works). `just setup` verifies Node/pnpm and runs
`pnpm --dir app/ui install --frozen-lockfile`.

## Check gates

Details and the full gate tables: [docs/checks.md](docs/checks.md) (简体中文:
[docs/checks.zh.md](docs/checks.zh.md)).

- pre-commit (fast): Rust fmt/check, secret scan, cargo machete, docs↔code
  alignment, strict frontend checks and build, strict clippy; a docs-only
  change runs only the secret scan and docs gate
- pre-push (heavy): cargo audit, cargo deny, npm audit, frontend tests and
  Rust tests; a docs-only push runs the docs gate only; dependency freshness
  is advisory in the scheduled security workflow
- pre-tag (release review): `githooks/pre-tag` checks tag↔workspace version,
  product version inheritance, `Cargo.lock`, the CHANGELOG section shape, the
  working tree and an advisory checklist; run it with `just tag-check`, create
  a tag with `just tag`
- CI: for code changes, frontend + Rust setup, `just verify`,
  `just build-release`, `just deps`, `just image`, the diff secret scan,
  macOS/Windows platform tests (Windows also runs strict clippy), and
  actionlint/shellcheck/check-docs self-test; for docs-only changes, the diff
  secret scan and the docs gate. All paths report through the `full check
  chain` gate.

The full discipline, including when a lint waiver is acceptable, is in
[AGENTS.md](AGENTS.md). Fix code first; waivers are code-level, minimal-scope,
and must carry a reason comment. The UI has strict TypeScript settings,
strict type-aware ESLint rules, `svelte-check`, and Prettier; do not relax the
config to silence an error.

## Docs must stay in sync

Documentation under `docs/` is bilingual (`docs/*.md` + `docs/*.zh.md`, plus
the two README landing pages) and must change together. Repository meta files
(`AGENTS.md`, `HANDOFF.md`, `CONTRIBUTING.md`, `SECURITY.md`, `CHANGELOG.md`)
are English-only. Changing lint configuration, the check chain, or the
frontend stack requires updating the affected pages in both languages (and the
README pair) in the same change. `githooks/check-docs` enforces the greppable
parts automatically, including mirror completeness and heading parity.

## Changelog

Record user-visible changes in the current release section (`## [Unreleased]`,
or the upcoming version's dated section while it is being prepared) in the
same commit ([AGENTS.md](AGENTS.md) §9); internal refactors, tests and CI-only
changes do not need an entry. `githooks/check-docs` validates the file skeleton,
and the release review (`just tag-check`) validates the dated section before
tagging.

## Pull requests

- Keep CI green; a failing `full check chain` job blocks merge.
- Small, focused PRs are easier to review.

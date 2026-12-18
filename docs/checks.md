# Checks

> English | [简体中文](checks.zh.md)

Checks run at five points:

| Moment | Gate | Weight | What it guards |
|--------|------|--------|----------------|
| every commit | `githooks/pre-commit` | fast | code quality: fmt, secrets, machete, docs sync, strict frontend checks/build, strict clippy |
| every branch push | `githooks/pre-push` | heavy | security, dependency policy, frontend tests, Rust tests |
| every release tag | `githooks/pre-tag` | light | release state: tag↔version, changelog shape, clean tree, advisory checklist |
| every PR / main push | `ci.yml` | full | deterministic gates, release build, platform tests, image smoke test, workflow/hook lint |
| weekly / manual | `security.yml` | audit | Rust and frontend advisories and dependency freshness on an unchanged tree |

pre-commit is the fast quality loop; pre-push runs the heavy checks; pre-tag is
a short release-readiness review. A tag-only push runs that review and stops.
The tagged commit's heavy gates ran when its branch was pushed, and rerunning
them on the tag would make the release depend on the local machine. The release
workflow reruns the deterministic gates and dependency policy from the tag's
commit, so a release does not depend on a local hook having run.

`githooks/pre-tag` is not part of `just check`: it needs a release state (a
dated changelog section, an empty `[Unreleased]`) and would fail on an ordinary
development commit.

## Tools

The Rust gates use four external tools; `just setup` installs any that are
missing and activates the git hooks:

```bash
cargo install cargo-machete cargo-audit cargo-outdated cargo-deny --locked
```

The product UI is a Tauri 2 application with a Svelte 5 + TypeScript + Vite
frontend. Building and checking it needs **Node.js 22.12+** and **pnpm 11**
(pinned to 11.28.5 in `app/ui/package.json`). `just setup` verifies both meet
the minimum versions and runs `pnpm --dir app/ui install --frozen-lockfile`.
Install Node before pnpm if the machine has neither; `corepack enable pnpm` is
one way to provide the pinned package manager.

`cargo fmt` and `cargo clippy` come from the toolchain declared in
`rust-toolchain.toml`. CI installs `cargo-machete`, `cargo-audit` and
`cargo-deny`; the scheduled security workflow also installs `cargo-outdated` for
its advisory freshness line. The composite
`.github/actions/frontend-setup` action installs Node, pnpm and the locked
frontend dependencies for CI and release jobs.

The image recipe (`just image`) additionally needs `musl-gcc` (the
`musl-tools` package on Debian/Ubuntu), `rustup`, and `docker` or `podman`; it
is Linux-only. CI and the release image job install `musl-tools`.

## The docs-only path (both `pre-commit` and `pre-push`)

A change whose paths are all markdown or under `docs/**` cannot move the code
gates, so both hooks classify it with `githooks/docs-only` before running
anything and take a two-gate path instead:

| Where | Runs | Skips |
|-------|------|-------|
| `githooks/pre-commit` | `githooks/check-secrets`, `githooks/check-docs` | `cargo fmt`, `cargo machete`, `pnpm --dir app/ui run check`, `pnpm --dir app/ui run build`, `cargo clippy` |
| `githooks/pre-push` | `githooks/check-docs` | `cargo audit`, `cargo deny`, `pnpm --dir app/ui audit --audit-level high`, `pnpm --dir app/ui run test`, `cargo test` |
| CI docs job | `githooks/check-secrets` (diff range), `githooks/check-docs` | Node, Rust toolchain and tests |
| CI lint job | `actionlint`, `shellcheck`, `tests/check-docs.sh` | nothing |

The shortcut uses the actual change set. The hooks read the staged paths for a
commit or the pushed range for a push, and `ci.yml` calls the same
`githooks/docs-only` script, so the hooks and CI classify a change the same
way. Assets, UI sources, manifests and lockfiles are code changes: they take the
full chain.

A docs-only change still runs the gates it can break: the secret scan, the
docs-alignment check, and the workflow/hook lint.

Anything ambiguous takes the full chain: an empty change set, a new branch with
no remote to diff against, a tag push, or a commit that mixes docs and code.

## On every commit: `githooks/pre-commit`

| # | Gate | Command | Purpose |
|---|------|---------|---------|
| 1 | fmt | `cargo fmt --all -- --check` | Rust code style |
| 2 | secrets | `githooks/check-secrets` | secret scan on staged changes |
| 3 | machete | `cargo machete` | unused Rust dependencies |
| 4 | docs | `githooks/check-docs` | docs ↔ code alignment |
| 5 | frontend check | `pnpm --dir app/ui run check` | svelte-check, strict ESLint, Prettier |
| 6 | frontend build | `pnpm --dir app/ui run build` | Vite bundle; a Windows cargo check needs it |
| 7 | clippy | `cargo clippy --workspace --all-targets --all-features -- -D warnings` | strict Rust lints |

Lines that must carry a secret-shaped string (e.g. key-format documentation)
take a `security-scan:allow` marker with a reason; `check-secrets` skips them.
A docs-only change runs gates 2 and 4 only.

`githooks/check-docs` also validates the CHANGELOG skeleton: exactly one
`[Unreleased]` section, the Keep a Changelog / Semantic Versioning header, and a
date on every version section.

## On every branch push: `githooks/pre-push`

| # | Gate | Command | Purpose |
|---|------|---------|---------|
| 8 | audit | `cargo audit` | RustSec security advisories |
| 9 | deny | `cargo deny check` | licenses / bans / advisories policy |
| 10 | npm audit | `pnpm --dir app/ui audit --audit-level high` | frontend security advisories |
| 11 | frontend test | `pnpm --dir app/ui run test` | Vitest unit tests |
| 12 | test | `cargo test --quiet --workspace` | Rust test suite |

A docs-only push runs the docs gate only. A push carrying a `v*` tag runs the
release review first; a tag-only push stops there. The freshness check is no
longer a blocking gate: it is an advisory line in the scheduled security
workflow, because a new upstream release is not a defect in this tree.

## On every tag: `githooks/pre-tag`

`githooks/pre-tag` is a short release review. `just tag` runs it before
creating the tag locally, and `githooks/pre-push` runs it for every `v*` tag in
a push. The push path reviews the tag's commit, not the working tree, so
re-pushing an old tag reviews that tag's state.

| # | Check | Purpose |
|---|-------|---------|
| 13 | tag name ↔ `[workspace.package]` version; the product uses `version.workspace = true`; `Cargo.lock` in sync | release identity |
| 14 | exactly one dated `## [x.y.z] - YYYY-MM-DD` section, with prose, and an empty `[Unreleased]` | release notes single source |
| 15 | clean working tree and absent tag (local `just tag` only) | the tag is the release state |
| 16 | advisory checklist: changelog audit, docs audit, green gates, explicit release decision | human/agent review |

A tag-only push stops after this review. The remote release workflow does not
rely on the local hook: it proves the tag commit is on `main`, reruns the
deterministic gates and dependency policy, and only then builds artifacts.

## CI: one required gate

`ci.yml` runs on every PR and every push to `main`. A `changes` job classifies
the diff with `githooks/docs-only` and publishes the commit range. For code
changes:

- `rust gates` scans the range for secrets, installs Node/pnpm, then runs
  `.github/actions/rust-gates`: `just verify`, `just build-release`, `just deps`,
  and a static musl GHCR image build with `just image`.
  - `just verify` includes the frontend check, build and unit tests.
  - `just deps` includes the npm audit.
- `platform tests` runs on `macos-26` and `windows-2022`. The Windows job
  installs the frontend, builds the Vite bundle, runs strict workspace clippy
  and then `cargo test --locked --workspace` so the Tauri code is compiled and
  tested. The macOS job only tests the backend and non-Windows app stub.
- `lint` runs `actionlint`, `shellcheck -x githooks/* tests/check-docs.sh`, and
  the `check-docs` self-test.

The Rust setup, frontend setup and gate steps are composite actions under
`.github/actions/`. CI, release and test-build use the same setup paths, so
toolchain, cache and tool installation do not drift between workflows.

For docs-only changes, `docs alignment` scans the range for secrets and runs
`githooks/check-docs`; the `lint` job still runs. Every path reports through
the always-running `full check chain` job, which is the required context in
branch protection, so a docs-only PR cannot wait for a check that never
appears. For the same reason the workflow does not use workflow-level
`paths-ignore`: the required context must exist on every PR.

`just check` is the local hook entry point (pre-commit + pre-push).
`just verify` is the context-free subset CI and release preflight use: Rust fmt,
docs, frontend check/build/tests, workspace clippy, and workspace tests with the
lockfile. It leaves out the network-dependent audit and freshness gates.

## Scheduled security

`.github/workflows/security.yml` runs weekly (Monday 03:00 UTC) and on manual
dispatch. It re-checks the unchanged tree with `cargo audit`, `cargo deny check`
and `pnpm --dir app/ui audit --audit-level high`, so an advisory published after
the last PR still surfaces. `cargo outdated --workspace` and
`pnpm --dir app/ui outdated` run as advisory steps with `continue-on-error`,
never as blocking gates.

## One-shot run

```bash
just check                 # local hooks: pre-commit + pre-push
just verify                # deterministic CI/release gates (no network audit)
just build-release         # release profile (LTO/panic=abort/strip)
just image                 # static musl binary + scratch GHCR image (smoke-tested)
just deps                  # machete + cargo audit/deny + npm audit
just freshness             # advisory: outdated Rust and frontend dependencies
just docs-gate-selfcheck   # a broken docs mirror must fail
just tag-check             # release review only, without creating a tag
just tag                   # release review + create the local annotated v* tag
just ui-install            # pnpm install --frozen-lockfile for app/ui
just ui-check              # svelte-check + strict ESLint + Prettier
just ui-build              # Vite production bundle for the Windows app
just ui-test               # Vitest unit tests
just run                   # build the frontend and run the Tauri product
```

`just check` does not include the release review: it is meant for ordinary
development commits. Other recipes: `just fmt` (auto-fix both ecosystems),
`just test` (build/test the UI, then the Rust workspace).

## When a gate blocks a change

Fix the code first. A waiver is a last resort and applies only in code,
preferably `#[expect(...)]` rather than `#[allow]`, at minimal scope, with a
reason comment. Frontend lint waivers follow the same rule: no `tsconfig.json`
or `eslint.config.js` weakening, no blanket file-level suppression; a single
line may use a reasoned ESLint suppression only when the code cannot be fixed.
Never weaken `[workspace.lints]`, the hooks, or CI. See
[Lint policy](lint-policy.md) and [AGENTS.md](../AGENTS.md).

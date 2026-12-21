# AGENTS.md — Repository Rules

This file governs AI coding agents (and, equally, human contributors) working
in this repository. Read it fully before making any change; when resuming an
interrupted session, treat it as a fresh entry and redo the §1 self-check.
HANDOFF.md records the current working state (decisions, open threads) — read
it right after this file. If this file contradicts the actual code, the code
wins — and §3 requires fixing the docs in the same change.

## 1. Entering the repository: routine self-check (every time)

Before touching anything, verify three things:

1. **pre-commit is enabled** — `git config core.hooksPath` must print
   `githooks`. If empty, run (prefer `just setup`, which also installs missing
   tools):

   ```bash
   git config core.hooksPath githooks
   ```

2. **check tools are installed** — four external tools must be on PATH
   (`cargo-outdated` is for the advisory `just freshness` recipe and the
   scheduled security workflow):

   ```bash
   command -v cargo-machete cargo-audit cargo-outdated cargo-deny
   ```

   Install whatever is missing (with `--locked`):

   ```bash
   cargo install cargo-machete cargo-audit cargo-outdated cargo-deny --locked
   ```

   Note: `cargo fmt` and `cargo clippy` are guaranteed by the components
   declared in `rust-toolchain.toml`; rustup installs them with the toolchain.
   The frontend additionally requires Node.js 22.12+ and pnpm 11; `just setup`
   verifies them and installs the locked dependencies in `app/ui`.

3. **toolchain** — `rust-toolchain.toml` declares `channel = "stable"`; rustup
   resolves the latest stable automatically. Never hardcode a version number
   and never bypass this file.

When in doubt about environment health, run `githooks/pre-commit` end to end
as a smoke test (the first run fetches the RustSec database; slowness is
normal).

## 2. Lint errors: waiver discipline

Principle: **fix the code first; a waiver is the last resort, and only
code-level.**

- Never "make errors disappear" by editing `Cargo.toml` `[workspace.lints]`,
  `githooks/pre-commit`, `tsconfig.json`, `eslint.config.js`, or any check
  command.
- When a waiver is truly needed, relax **in code only**:
  - prefer `#[expect(clippy::lint_name)]` (it starts producing a compile
    warning once the lint stops firing, preventing stale allows), fall back to
    `#[allow(clippy::lint_name)]`;
  - minimal scope: a single statement or one function; never function groups,
    module-level `#![allow(...)]`, or crate-level relaxation;
  - a one-line reason comment at the waiver point is mandatory (plus a linked
    issue, if any).
  - frontend waivers follow the same principle: fix the expression or type; a
    single-line reasoned ESLint suppression is the last resort, never a
    config-level or file-level relaxation.
- Only two legitimate scenarios:
  1. **genuinely unavoidable** — the business need demands it and no equally
     reasonable alternative exists;
  2. **upstream problems** — false positives, macro/derive-generated code, or
     audit noise from dependencies themselves (e.g. RustSec unmaintained
     notices).
- All other audits and extra checks (machete, audit, deny, docs-sync, and
  anything added later) follow the **same discipline**: fix if
  fixable; waive only as above when truly unfixable. Never delete, comment
  out, or bypass a check.
- The chain has three local moments: **fast gates** (`githooks/pre-commit`:
  fmt / secrets / machete / docs / frontend check+build / clippy) run on
  commit, **heavy gates**
  (`githooks/pre-push`: cargo audit / cargo deny / npm audit / frontend tests
  / Rust tests) run on push, and the **release
  review** (`githooks/pre-tag`: tag↔version, changelog shape, clean tree,
  advisory checklist) runs on a `v*` tag. CI runs the context-free gates
  (`just verify`, `just deps`, `just build-release`, `just image`) plus
  macOS/Windows tests, Windows Tauri clippy and workflow/hook lint; a scheduled
  security workflow
  re-checks advisories on an unchanged tree. The release review is not part of
  `just check`.
  All of them are "the checks" and bound by this discipline.

## 3. Before every commit: docs ↔ code alignment (every commit)

- Verify the docs still tell the truth about the code:
  - lint tables in docs/lint-policy.md / docs/lint-policy.zh.md ↔
    `[workspace.lints]` in `Cargo.toml` and the UI lint configs;
  - gate tables in docs/checks.md / docs/checks.zh.md ↔ the actual commands in
    the hooks (`githooks/pre-commit`, `githooks/pre-push` and
    `githooks/pre-tag`);
  - README.md / README.zh.md as landing pages: quick-start commands, docs
    index links, and feature claims still hold;
  - toolchain description ↔ `rust-toolchain.toml`; layout ↔
    docs/structure(.zh).md; command examples; version numbers;
  - source doc comments (`//!` / `///`) ↔ actual behavior.
- **Mirror scope.** Every page under `docs/` (`*.md` + `*.zh.md`) and the
  README pair are bilingual and must change together; never update one
  language only. Repository meta files (`AGENTS.md`, `HANDOFF.md`,
  `CONTRIBUTING.md`, `SECURITY.md`, `CHANGELOG.md`) are English-only by
  decision — do not create `*.zh.md` for them.
- Changing lint config or the check chain requires syncing the affected docs
  pages, both READMEs, and this file **in the same commit**.
- The mechanical part is automated in `githooks/check-docs`, wired into the
  pre-commit chain. It only covers greppable invariants (hook commands ↔
  docs/checks in both directions, lint names ↔ docs/lint-policy, edition,
  channel, just recipes cited by live pages, README docs index, mirror
  completeness and heading parity, CI/release/security/GHCR wiring,
  composite actions, target matrix, SBOM and attestation wiring, CHANGELOG
  extraction and skeleton, test-build entry, release profile, image recipe,
  secret-scan and pre-tag wiring).
  **Semantic alignment** (outdated prose, runnable examples, consistent tone)
  cannot be mechanized — it stays with the agent or a human reviewer.

## 4. Commit message convention

- **English only**, regardless of the author's language.
- Conventional Commits prefixes: `feat:`, `fix:`, `docs:`, `chore:`,
  `refactor:`, `test:`, `ci:`, `perf:`.
- Subject line: imperative mood ("add", not "added"), ≤ 72 characters, no
  trailing period.
- Body (optional): explain **why**, wrap long lines; breaking changes append
  `!` to the type and carry a `BREAKING CHANGE:` footer.
- Every commit must pass the pre-commit gate — it runs automatically; do not
  use `--no-verify`.

## 5. Releases: tag-driven, automated

- **Releases are tag-driven.** The only trigger of a release is pushing a
  `v*` tag; `.github/workflows/release.yml` owns the whole flow and no other
  path publishes a release.
- `CHANGELOG.md` is the **single source of release notes**, maintained in
  [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) format and
  following [Semantic Versioning](https://semver.org/spec/v2.0.0.html).
- During development, record notable changes under `## [Unreleased]` — or in
  the upcoming release's dated section once it exists and that release is
  being prepared.
- Before tagging, move that content into a dated section:
  `## [x.y.z] - YYYY-MM-DD` (the git tag is the same version with a `v`
  prefix, e.g. `v0.2.0`).
- Pushing a `v*` tag triggers `.github/workflows/release.yml`, which:
  1. proves the tag commit is on `main`, verifies `Cargo.lock` with `--locked`,
     and re-runs `just verify` and `just deps`,
  2. creates a **draft** GitHub Release from the matching `CHANGELOG.md`
     section,
  3. builds the five target archives (Linux x86_64/arm64 static musl, macOS
     arm64/x86_64, Windows x86_64) with SHA-256 checksums, generates a
     CycloneDX SBOM and build attestations, and builds/smoke-tests/pushes the
     `ghcr.io` image,
  4. publishes the draft only after every artifact is ready.
- Release targets and the binary name are data, not workflow literals:
  `.github/targets.json` holds the target matrix, and the release/test-build
  plan jobs read the product package name from `app/Cargo.toml`. The version
  lives in `[workspace.package]`; the product inherits it.
- The `publish` job runs in the `release` environment. Configure required
  reviewers on that environment to make a public release wait for approval;
  the draft and all assets exist before the job starts.
- A missing, duplicated, undated or empty changelog section **fails the
  release**. Fix: add or correct the section, delete and re-push the tag.
  Never hand-edit release notes on GitHub; the changelog is the source.
- **Run the review before creating a tag.** `just tag-check` runs
  `githooks/pre-tag` without tagging; `just tag` runs it and creates the
  annotated tag only after it passes. `githooks/pre-push` runs the same review
  for every `v*` tag in a push, against the tag's commit. A tag-only push
  stops after the review; the tagged commit's heavy gates ran on its branch
  push, so run `just check` on the commit first if it never went through one.
- The review checks: tag name ↔ `[workspace.package]` version, product version
  inheritance, `Cargo.lock` sync,
  exactly one dated `## [x.y.z] - YYYY-MM-DD` section with prose and an empty
  `[Unreleased]`, a clean working tree and an absent tag (local mode), plus an
  advisory checklist. `release.yml` re-enforces the version, changelog,
  ancestry, lock and gate invariants remotely; a failed platform or image
  leaves a draft, never a partial public release.
- **Tag the release state.** Create the tag on the commit that contains the
  version, the changelog section and the release-state docs. A docs commit
  pushed after the tag is outside that release. If a published tag is wrong,
  treat the fix as a re-release and get explicit approval.
- **Pre-releases are supported.** A SemVer tag with a prerelease suffix
  (`vX.Y.Z-rc.N`) is marked as a GitHub prerelease, is not marked "Latest",
  and does not move the GHCR `latest` tag; only its version tag is pushed.
  Stable tags set both "Latest" markers. The release profile and `--locked`
  build apply to every target.
- **Tag-push policy: no casual release pushes.** Commits are always allowed —
  the fast gates guard them and they trigger nothing public. Pushing a `v*`
  tag is a deliberate release act; **all** of the following must hold before
  pushing one:
  1. an explicit human request (agents must never create release tags on
     their own initiative);
  2. the workspace version in `Cargo.toml` equals the tag version, the product
     inherits it, and `Cargo.lock` is in sync;
  3. exactly one dated `## [x.y.z] - YYYY-MM-DD` section exists in
     `CHANGELOG.md`, with prose, and `[Unreleased]` is empty;
  4. `just check` is green on the tagged commit (and `just tag-check` passes).
  Re-tagging is allowed only to fix a failed release (delete the tag, fix,
  re-push). For verifying a commit without releasing, use CD test builds (§6).

## 6. CD test builds: per-commit, per-platform artifacts

- `.github/workflows/test-build.yml` builds **test artifacts** from any
  commit without creating a release: dispatch it manually from the Actions
  tab, choose a `ref` (full commit SHA, branch, or tag) and `targets`
  (`linux`, `macos`, `windows`).
- Artifacts are ephemeral (7-day retention) and are never a Release — do not
  hand out release links for them, and do not reference them in the
  changelog.
- Typical uses: verifying that a specific commit compiles on all platforms
  before tagging (§5), and reproducing platform-specific issues on an exact
  commit.

## 7. Deriving a new project from this template

- Click **Use this template**, then follow the rename checklist in
  docs/using-this-template.md. The main trap is `app/Cargo.toml`: its package
  name drives the binary, release archive names, test-build artifact paths and
  the image build arg; `[workspace.package]` in the root `Cargo.toml` owns the
  version and common metadata. `app/tests/cli.rs` derives its binary env name
  from the product package, and the release and test-build workflows read that
  name from `app/Cargo.toml`.
- After renaming: `just setup` → `just check` → first commit (the pre-commit
  gate runs automatically and `just check` is the safety net for anything
  missed).
- Start the project changelog in `CHANGELOG.md` under `## [Unreleased]` (§5).

## 8. Day-to-day operations

- commit → fast gates; push to a branch → heavy gates; **push of a `v*` tag →
  release review, then release (§5, deliberate)**; a docs-only commit or push
  takes the two-gate path (`githooks/docs-only`). PR or push to `main` → CI
  classifies the change set: code runs the secret scan, frontend setup,
  `just verify` (Rust and frontend), `just build-release`, `just deps` (cargo
  and npm audits), `just image`, macOS/Windows tests, Windows Tauri clippy and
  workflow/hook lint; docs run the secret scan and the docs gate. CI, release
  and test-build share `.github/actions/rust-setup`,
  `.github/actions/frontend-setup` and `.github/actions/rust-gates`.
  The always-present `full check chain` job is the required check, so a
  docs-only PR is not blocked by a missing context. Branch protection on
  `main` requires that check, forbids force-pushes, and auto-deletes merged
  branches. A weekly security workflow re-checks advisories without a push.
- Formatting: `just fmt` auto-fixes; `just check` rehearses the local hooks
  before committing; `just verify` runs the deterministic CI/release subset.
- Dependencies: add or remove them only through cargo — `cargo add` (add
  `--dev` for dev-dependencies, `--package` in workspaces) and
  `cargo remove`. Never hand-edit the `[dependencies]` / `[dev-dependencies]`
  tables in `Cargo.toml`: `cargo add` resolves a compatible version
  requirement and updates `Cargo.lock` in the same step, avoiding
  hand-written specs that drift from the lock or trip the dependency gates.
  Frontend dependencies are added with `pnpm --dir app/ui add`
  (or `add -D`) and kept in `app/ui/pnpm-lock.yaml`; do not hand-edit the
  dependency block or delete the lockfile.
- Maintenance: Dependabot opens grouped weekly updates for GitHub Actions,
  cargo and npm dependencies; they merge only with CI green. `cargo outdated
  --workspace` and `pnpm outdated` are advisory in the scheduled security
  workflow, not blocking gates.
- Security reports go through GitHub's private vulnerability reporting
  (SECURITY.md), never public issues.

### Remote Windows testing profile

The generic remote-Windows workflow is the project-owned skill at
`.agents/skills/use-remote-windows/` (bootstrap helper, Windows-MCP state, UIA
loop and safety rules). Its Python adapter/helper tests are outside
`just check`; run both test files explicitly with `uv run` when changing the
skill (see the skill README). This repository's application profile adds:

- The remote target must run the `enable-touchpad` Tauri test build; WebView2
  Runtime is required by its form-control UI.
- Upload test builds through the AweSun `file` session; do not assume a manual
  browser download on the target.
- After actions that exercise the focused-WebView2 fallback, read the
  application trace at
  `%APPDATA%\enable-touchpad\enable-touchpad-webview.ndjson`.
- Windows-MCP input is injected input. The project's exit guard filters
  `LLKHF_INJECTED`; Windows-MCP cannot validate physical `CapsLock`, low-level
  hook or precision-touchpad behavior. Use a virtual USB HID or real hardware
  for that validation.

## 9. Working discipline (daily rules)

- **Stage with eyes open.** Review `git status` and stage selectively
  (`git add -p`); never blanket `git add -A` while the worktree holds
  unrelated changes. One commit = one logical change: features, refactors,
  and fixes do not share a commit.
- **main stays releasable.** Direct pushes to main are allowed, so CI red on
  main is the top priority — fix it before starting new work; experiments go
  to a branch.
- **No drive-by dependency upgrades.** Upgrades are Dependabot's job (or a
  dedicated commit); never bundle them into feature work — keep bisect clean.
- **CHANGELOG as you go.** A user-visible change and its entry in the current
  release section (`## [Unreleased]`, or the upcoming release's dated section
  while it is being prepared) land in the same commit; never backfill at
  release time (§5).
- **Prove it, don't assume it.** Every "it works" claim must be backed by
  real command output from this session; no output, no claim.
- **Check UI in its target webview.** A Linux Vite preview does not show
  WebView2 form-control layout. For a visual change, check a Windows test
  build or record that the check is still pending.
- **No corpses.** Commented-out code and `todo!()` stubs get removed, not
  accumulated (the `todo` lint already watches).
- **End-of-session ritual.** A session ends with `just fmt` + `just check`,
  everything committed and pushed — never a dirty tree, never unpushed
  commits.
- **Timebox rabbit holes.** Three failed attempts on the same problem: stop,
  write the findings into HANDOFF.md, and ask the human.
- **Clear → act; ambiguous or irreversible → ask.** Renames, deletions,
  settings changes, and anything touching releases need the human's go.
- **Secrets never enter the repository.** Tokens, keys, and credentials live
  in repo settings / environment only — never in code, docs, or commits.
  Enforced mechanically by `githooks/check-secrets` in the pre-commit chain;
  a line that must carry a secret-shaped string takes a
  `security-scan:allow` marker with a reason.

## 10. Documentation map

| Question | Where |
|----------|-------|
| How to derive and rename a new project | docs/using-this-template.md |
| What each gate runs, how to handle a block | docs/checks.md |
| Lint levels and waiver rules | docs/lint-policy.md |
| Release mechanics, test builds | docs/release.md |
| What every file in this repo is for | docs/structure.md |
| Current working state, decisions, open threads | HANDOFF.md |

Every page under `docs/` has a `*.zh.md` counterpart, and the README pair is
mirrored; repository meta files (`AGENTS.md`, `HANDOFF.md`, `CONTRIBUTING.md`,
`SECURITY.md`, `CHANGELOG.md`) are English-only. §3 governs the sync.

## 11. One-line summary

> Self-check the environment on entry; when a check blocks you, fix the code —
> waive only as a last resort, locally, with a named reason; keep docs and
> code in the same commit; write commit messages in english; commits are free,
> release tags are deliberate; let releases speak through CHANGELOG.md; prove
> every claim with real output; end sessions clean; secrets never enter the
> repo.

# Using this template

> English | [简体中文](using-this-template.zh.md)

This repository started from the **rust-agents-template** and is now the
`enable-touchpad` project. It already has strict lints, layered hooks, CI and
a release pipeline. If you fork it and rename it, use the checklist below;
the list covers every file to change. To find leftovers:

```bash
grep -rn "enable-touchpad" . --exclude-dir={.git,target}
```

## Rename checklist

| # | File | What to change |
|---|------|----------------|
| 1 | `Cargo.toml` | `name`, `description`, `repository`; reset `version` if you like |
| 2 | `Cargo.lock` | no manual edit: regenerate with `cargo build` (or delete it first) |
| 3 | `README.md` / `README.zh.md` | title, badge URLs, clone URL, intro text |
| 4 | `LICENSE` / `LICENSE-MIT` / `LICENSE-APACHE` | copyright holder and year |
| 5 | `SECURITY.md`, `CONTRIBUTING.md`, `AGENTS.md` | optional: adjust contact or wording |
| 6 | `src/lib.rs`, `src/main.rs` | crate-level doc comments (missing_docs is enforced) |
| 7 | `justfile` | top comment (cosmetic) |

The binary name, release archive paths, test-build artifact paths and image
build arg come from `Cargo.toml`. The `tests/cli.rs` binary env name uses
`CARGO_PKG_NAME`. Those files need no edit.

Files that need no change: `rust-toolchain.toml`, `deny.toml`, `githooks/*`,
`.editorconfig`, `docs/*` (relative links), `.github/dependabot.yml`,
`.github/targets.json`, `tests/cli.rs`, `.github/workflows/release.yml`,
`.github/workflows/test-build.yml`, `Containerfile`.

## After renaming

```bash
just setup        # activate hooks + install tools
just check        # full chain — will catch anything you missed
git add -A && git commit -m "chore: rename project"   # pre-commit runs here
```

`just check` reruns the checks and catches a rename you missed.

## Daily development

- commits run the fast gates; pushes run the heavy gates (see
  [Checks](checks.md))
- when a gate blocks the change, fix the code first. Waivers are code-level and
  need a reason ([Lint policy](lint-policy.md))
- to ship binaries, run `just tag` for the local review and tag, then push the
  `v*` tag ([Release](release.md))
- the GHCR image name follows the repository name automatically; make the
  package public in its package settings if the derived project should publish
  it publicly

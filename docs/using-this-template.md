# Using this template

> English | [简体中文](using-this-template.zh.md)

This repository started from the **rust-agents-template** and is now the
`enable-touchpad` project. It already has strict Rust and TypeScript lints,
layered hooks, CI and a release pipeline. If you fork it and rename it, use the
checklist below; the list covers every file to change. To find leftovers:

```bash
grep -rn "enable-touchpad" . --exclude-dir={.git,target,node_modules}
```

## Rename checklist

| # | File | What to change |
|---|------|----------------|
| 1 | `Cargo.toml` | `[workspace.package]` metadata and backend package `name`, `description`, `repository`; reset the version if you like |
| 2 | `app/Cargo.toml` | product package `name`, `description`; it inherits the workspace version |
| 3 | `Cargo.lock` | no manual edit: regenerate with `cargo build` (or delete it first) |
| 4 | `app/tauri.conf.json` | `productName`, `identifier`, window title and CSP if needed |
| 5 | `app/ui/package.json` | UI package name and `packageManager` if you pin a different pnpm |
| 6 | `app/ui/index.html`, `app/ui/src/App.svelte` | visible product copy and title |
| 7 | `README.md` / `README.zh.md` | title, badge URLs, clone URL, intro text |
| 8 | `LICENSE` / `LICENSE-MIT` / `LICENSE-APACHE` | copyright holder and year |
| 9 | `SECURITY.md`, `CONTRIBUTING.md`, `AGENTS.md` | optional: adjust contact or wording |
| 10 | `src/lib.rs`, `src/backend.rs`, `app/src/main.rs`, `app/src/app.rs` | crate/module docs and product strings |
| 11 | `justfile` | top comment and the image default tag if desired |

The product binary name, release archive paths, test-build artifact paths and
image build arg come from `app/Cargo.toml`. `app/tests/cli.rs` uses the binary
environment name derived from that package. The backend package at the root is
a library only.

Files that need no change: `rust-toolchain.toml`, `deny.toml`, `githooks/*`,
`.editorconfig`, `docs/*` (relative links), `.github/dependabot.yml`,
`.github/targets.json`, `.github/workflows/*.yml`, the composite actions under
`.github/actions/`, `Containerfile`.

## After renaming

```bash
just setup        # activate hooks, install cargo tools and pnpm dependencies
just check        # full chain — will catch anything you missed
git add -A && git commit -m "chore: rename project"   # pre-commit runs here
```

`just check` reruns the checks and catches a rename you missed. Node.js 22.12+
and pnpm 11 are required for the frontend; `just setup` verifies them and runs
`pnpm --dir app/ui install --frozen-lockfile`.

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
- the Windows binary is the Tauri app; the other targets are stubs until real
  platform adapters exist

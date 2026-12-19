# Lint policy

> English | [简体中文](lint-policy.zh.md)

## Rust

The root backend and the Tauri app inherit the same strict table from
`[workspace.lints]` in `Cargo.toml`:

| Lint | Level |
|------|-------|
| `unsafe_code` | forbid |
| `missing_docs` | warn |
| clippy `all` | deny |
| clippy `pedantic` | deny |
| clippy `unwrap_used` / `expect_used` / `dbg_macro` | deny |
| clippy `todo` | warn |

The pre-commit hook also passes `-D warnings`, so every warning above,
including `missing_docs` and `todo`, becomes a hard error at commit time. The
Windows-only FFI crate keeps its own narrow exception table: `unsafe_code` is
`deny` there so each mandatory FFI function carries a function-local
`#[expect(unsafe_code)]` with a safety reason; the expectation warns if the
call disappears and the waiver becomes stale.

## Frontend

The Svelte 5 settings UI in `app/ui` is held to the same rule: fix the code
first.

| Tool | Setting |
|------|---------|
| TypeScript | `strict`, `noUncheckedIndexedAccess`, `exactOptionalPropertyTypes`, `noImplicitOverride`, `noFallthroughCasesInSwitch`, `noUnusedLocals`, `noUnusedParameters`, `verbatimModuleSyntax` |
| `svelte-check` | `--fail-on-warnings` |
| ESLint | `@eslint/js` recommended, `typescript-eslint` `strictTypeChecked` + `stylisticTypeChecked`, `eslint-plugin-svelte` recommended, `--max-warnings=0` |
| Prettier | `--check` over source, configuration and CSS |
| Vite build | required before a Windows `cargo check` or test |

The check runs in `githooks/pre-commit`, `just verify` and CI. The test suite is
Vitest; the dependency audit is `pnpm audit --audit-level high` in pre-push, CI
and the scheduled security workflow.

## Waivers

Fix the code first. A waiver is a last resort and applies only in code.

- Never "make errors disappear" by editing `[workspace.lints]`, the hooks, CI,
  `tsconfig.json`, `eslint.config.js` or Prettier settings.
- Rust: relax at statement or single-function scope, with a one-line reason
  comment. Prefer `#[expect(clippy::lint_name)]`; it starts warning once the
  lint stops firing, which prevents stale allowances. Fall back to
  `#[allow(clippy::lint_name)]`. Never use module-level `#![allow(...)]` or
  crate-level relaxation.
- Frontend: fix the expression or type. If a rule truly cannot fire correctly
  at one line, use a single-line reasoned suppression at that line; no
  file-level or config-level relaxation. A waiver must be reviewable in the
  diff.
- A waiver is legitimate only for genuinely unavoidable usage, or for upstream
  false positives such as macros, generated code, or dependency audit noise.

The same discipline applies to every other gate (machete, audit, deny, docs-sync,
frontend checks, and anything added later). Full rules: [AGENTS.md](../AGENTS.md).

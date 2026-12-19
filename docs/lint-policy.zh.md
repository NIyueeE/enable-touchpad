# Lint 策略

> [English](lint-policy.md) | 简体中文

## Rust

根后端与 Tauri app 从 `Cargo.toml` 的 `[workspace.lints]` 继承同一张严格表:

| Lint | 级别 |
|------|------|
| `unsafe_code` | forbid |
| `missing_docs` | warn |
| clippy `all` | deny |
| clippy `pedantic` | deny |
| clippy `unwrap_used` / `expect_used` / `dbg_macro` | deny |
| clippy `todo` | warn |

pre-commit hook 还会传入 `-D warnings`,因此上面每一条警告,包括
`missing_docs` 和 `todo`,在提交时都会变成硬错误。仅 Windows 的 FFI crate
保留自己有限的例外表:`unsafe_code` 在那里是 `deny`,这样每个必需的 FFI
函数都带一个函数局部的 `#[expect(unsafe_code)]` 与安全原因;当对应调用被移除、
放行过期时,这条 expect 会产生警告。

## 前端

`app/ui` 中的 Svelte 5 设置 UI 遵循同一原则:先修代码。

| 工具 | 设置 |
|------|------|
| TypeScript | `strict`、`noUncheckedIndexedAccess`、`exactOptionalPropertyTypes`、`noImplicitOverride`、`noFallthroughCasesInSwitch`、`noUnusedLocals`、`noUnusedParameters`、`verbatimModuleSyntax` |
| `svelte-check` | `--fail-on-warnings` |
| ESLint | `@eslint/js` recommended、`typescript-eslint` `strictTypeChecked` + `stylisticTypeChecked`、`eslint-plugin-svelte` recommended、`--max-warnings=0` |
| Prettier | 对源码、配置和 CSS 执行 `--check` |
| Vite build | Windows 的 `cargo check` 或测试前必须构建 |

该检查在 `githooks/pre-commit`、`just verify` 和 CI 中运行。测试用 Vitest;
依赖审计在 pre-push、CI 与定时安全流程中运行
`pnpm audit --audit-level high`。

## 放行

先修代码。放行是最后手段,而且只作用于代码。

- 不要通过修改 `[workspace.lints]`、hook、CI、`tsconfig.json`、
  `eslint.config.js` 或 Prettier 设置来"让错误消失"。
- Rust:放行范围限于单条语句或单个函数,并且必须写一行原因注释。优先使用
  `#[expect(clippy::lint_name)]`:lint 不再触发时它会开始警告,可以避免过期
  的放行。也可以退回 `#[allow(clippy::lint_name)]`。不要使用模块级
  `#![allow(...)]` 或 crate 级放松。
- 前端:修表达式或类型。如果某条规则确实会在某一行误报,只能在该行使用
  带原因的抑制;不做文件级或配置级放松。放行必须能在 diff 中审阅。
- 只有两种情况可以放行:确实无法避免的用法,或上游误报,例如宏、生成代码
  或依赖审计噪音。

同一套规则适用于其他所有检查门(machete、audit、deny、docs-sync、前端检查
以及以后新增的检查)。完整规则见 [AGENTS.md](../AGENTS.md)。

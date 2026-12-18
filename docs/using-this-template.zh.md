# 从本模板派生新项目

> [English](using-this-template.md) | 简体中文

本仓库从 **rust-agents-template** 派生而来,现在是 `enable-touchpad` 项目,
已经自带严格的 Rust 与 TypeScript lint、分层 hook、CI 和发布流水线。如果你
fork 后要改名,使用下面的清单;它列出了需要改动的全部文件。要查找残留:

```bash
grep -rn "enable-touchpad" . --exclude-dir={.git,target,node_modules}
```

## 改名清单

| # | 文件 | 要改什么 |
|---|------|----------|
| 1 | `Cargo.toml` | `[workspace.package]` 元数据与后端包 `name`、`description`、`repository`;`version` 想重置就重置 |
| 2 | `app/Cargo.toml` | 产品包 `name`、`description`;它继承 workspace 版本 |
| 3 | `Cargo.lock` | 无需手动改:用 `cargo build` 重新生成(也可以先删掉) |
| 4 | `app/tauri.conf.json` | `productName`、`identifier`、窗口标题与必要时的 CSP |
| 5 | `app/ui/package.json` | UI 包名;如果固定不同 pnpm 版本,也更新 `packageManager` |
| 6 | `app/ui/index.html`、`app/ui/src/App.svelte` | 可见的产品文案与标题 |
| 7 | `README.md` / `README.zh.md` | 标题、徽章 URL、克隆 URL、简介文案 |
| 8 | `LICENSE` / `LICENSE-MIT` / `LICENSE-APACHE` | 版权持有人与年份 |
| 9 | `SECURITY.md`、`CONTRIBUTING.md`、`AGENTS.md` | 可选:调整联系方式或措辞 |
| 10 | `src/lib.rs`、`src/backend.rs`、`app/src/main.rs`、`app/src/app.rs` | crate/模块文档与产品字符串 |
| 11 | `justfile` | 顶部注释,以及需要时的镜像默认 tag |

产品二进制名、发布归档路径、test-build 产物路径和镜像 build arg 都来自
`app/Cargo.toml`。`app/tests/cli.rs` 使用由该包派生的二进制环境变量名。根目录
的后端包只是库。

无需改动的文件:`rust-toolchain.toml`、`deny.toml`、`githooks/*`、
`.editorconfig`、`docs/*`(均为相对链接)、`.github/dependabot.yml`、
`.github/targets.json`、`.github/workflows/*.yml`、
`.github/actions/` 下的 composite action、`Containerfile`。

## 改完之后

```bash
just setup        # 激活 hook、安装 cargo 工具与 pnpm 依赖
just check        # 全链检查 —— 会帮你抓出漏改的地方
git add -A && git commit -m "chore: rename project"   # pre-commit 在此自动运行
```

`just check` 会重新运行检查,抓出漏掉的名字。前端需要 Node.js 22.12+ 与
pnpm 11;`just setup` 会验证它们并运行
`pnpm --dir app/ui install --frozen-lockfile`。

## 日常开发

- 提交运行快检查,推送运行重检查(见 [检查](checks.zh.md))
- 检查门拦住改动时,先修代码。放行只能作用于代码,并需要原因注释
  ([Lint 策略](lint-policy.zh.md))
- 要发布二进制,先运行 `just tag` 做本地审查并创建标签,再推送 `v*` 标签
  ([发布](release.zh.md))
- GHCR 镜像名自动跟随仓库名;派生项目要公开发布时,在包的设置里把可见性
  改成 public
- Windows 二进制是 Tauri 应用;其他目标在真正的平台适配器出现前是占位程序

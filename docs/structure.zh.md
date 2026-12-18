# 项目结构

> [English](structure.md) | 简体中文

| 路径 | 用途 |
|------|------|
| `src/lib.rs` | 后端库：模块导出与无界面 Windows `run()` 组合根 |
| `src/main.rs` | 二进制入口：`--version` 与非 Windows 占位输出 |
| `src/config.rs` | `AppConfig` 模型、默认值、校验、`config.json` 读写 |
| `src/error.rs` | 共享的 `BackendError` 类型 |
| `src/keys.rs` | 可绑定键白名单、W3C/旧短名解析与 Windows VK 映射 |
| `src/generator.rs` | kanata 配置生成器：`tap-hold-press` 的 CapsLock、鼠标层与配置键 |
| `src/paths.rs` | 跨平台用户数据目录解析 |
| `src/logging.rs` | 文件日志初始化，数据目录不可用时回退到可执行文件目录 |
| `src/instance.rs` | 基于操作系统文件锁的单实例保护 |
| `src/engine/mod.rs` | 引擎边界、编译期平台选择与 `LayerEvent` |
| `src/engine/windows.rs` | 内嵌 kanata、回环层监听与延迟安装的自动重复过滤 |
| `src/engine/unsupported.rs` | 非 Windows 引擎占位 |
| `src/touchpad/mod.rs` | 唯一平台切口：`Touchpad` trait、`SyncOutcome`、编译期 `current()` |
| `src/touchpad/windows.rs` | Windows 11 精确式触摸板状态查询与 Ctrl+Win+F24 组合键控制 |
| `src/touchpad/unsupported.rs` | 非 Windows 触摸板占位 |
| `src/watchdog.rs` | 目标状态策略：层开/关、settle 守卫、失败退避 |
| `etp-ffi/` | 仅 Windows 的 FFI 叶子 crate：触摸板状态查询、组合键注入、自动重复过滤 |
| `assets/` | 保留的图标/logo 资产：多尺寸 `icon.ico`（exe 资源）、留给未来前端的 `icon_16.png` / `icon_32.png`、`src/` 原始设计图与 `make_icons.py` 再生成脚本 |
| `build.rs` | 把 `assets/icon.ico` 作为 exe 图标资源嵌入（宿主没有 Win32 资源编译器时降级为告警） |
| `tests/cli.rs` | 二进制 `--version` 输出的 smoke test |
| `tests/check-docs.sh` | 自检：文档镜像破坏时必须失败 |
| `Cargo.toml` | 清单：workspace 与根包、严格 `[lints]`、优化过的 release profile、包元数据 |
| `Cargo.lock` | 入库提交（二进制项目惯例） |
| `rust-toolchain.toml` | `channel = "stable"` + clippy/rustfmt 组件 |
| `justfile` | `just setup`（hook + 工具）/ `fmt` / `test` / `check`（本地 hook）/ `verify`（CI/release 确定性门）/ `build-release` / `image`（静态 musl + GHCR smoke test）/ `deps` / `freshness` / `docs-gate-selfcheck` / `tag-check` / `tag` |
| `deny.toml` | cargo-deny 策略：许可证 / 禁用项 / 通告 / 来源 |
| `githooks/pre-commit` | 快门：fmt、secrets、machete、docs、clippy；仅文档改动走两门路径 |
| `githooks/pre-push` | 重门：audit、deny、test；仅文档推送只跑文档门；推送 `v*` 标签时先跑发布审查 |
| `githooks/pre-tag` | 轻量发布审查：标签↔版本、`Cargo.lock`、CHANGELOG 形状、干净工作区 / 标签不存在、检查清单 |
| `githooks/docs-only` | 变更集分类器：全部文档路径 → 两门路径；CI 调用同一脚本 |
| `githooks/check-docs` | 文档与代码对齐门：双向命令、lint、配方、镜像、CI/release 接线 |
| `githooks/check-secrets` | 暂存区密钥扫描，CI 支持提交范围 |
| `.github/actions/rust-setup/action.yml` | composite setup：Rust 工具链、缓存、cargo 工具、可选 `just` |
| `.github/actions/rust-gates/action.yml` | composite 门：`just verify` / `build-release` / `deps` / `image` |
| `.github/targets.json` | 发布与测试构建目标矩阵：Linux x86_64/arm64、macOS arm64/x86_64、Windows x86_64 |
| `.github/workflows/ci.yml` | CI：分类；diff 密钥扫描；共享 Rust 门；macOS/Windows 测试；actionlint/shellcheck/check-docs 自检；始终存在的 `full check chain` 门 |
| `.github/workflows/release.yml` | 推送 `v*` 标签 → 预检 → draft release + 五份归档/校验和 + SBOM + attestation + GHCR 镜像 → 受保护的发布 |
| `.github/workflows/test-build.yml` | 从共享目标配置手动触发任意 commit 的测试构建 |
| `.github/workflows/security.yml` | 每周/手动 `cargo audit` + `cargo deny`；建议性的 `cargo outdated` |
| `.github/dependabot.yml` | 每周分组的 actions + cargo 依赖更新 |
| `AGENTS.md` | AI 编码代理（以及人类）的守则 |
| `HANDOFF.md` | 交接文档：当前状态、决策与开放事项 |
| `CONTRIBUTING.md` | 贡献指南 |
| `SECURITY.md` | 漏洞报告政策 |
| `LICENSE`（+ `LICENSE-MIT` / `LICENSE-APACHE`） | MIT OR Apache-2.0 |
| `Containerfile` | scratch 镜像；`BIN` 构建参数由 `just image` 提供 |
| `.dockerignore` | 镜像构建上下文：只含二进制与 `Containerfile` |
| `.editorconfig` | 跨编辑器格式基础 |
| `.agents/skills/` | 项目级 skill 根目录：每个 `<name>/SKILL.md`（或 `<name>.md`）会在本仓库会话中发现；`.gitkeep` 保持空目录被跟踪 |
| `docs/` | 模块化文档（本目录） |

另见：[检查](checks.zh.md) · [Lint 策略](lint-policy.zh.md) · [发布](release.zh.md)

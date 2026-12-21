# 项目结构

> [English](structure.md) | 简体中文

| 路径 | 用途 |
|------|------|
| `.agents/skills/use-remote-windows/` | 从 `OrayDev/awesun-cli-skill` v1.0.6(MIT) fork 出的项目自有 Agent Skill:以 Windows-MCP 为必需引擎、显式注入输入交接的 UIA-first 远程 Windows 工作流,以及上游 `awesun-cli` 场景指南与坐标辅助脚本 |
| `.agents/skills/use-remote-windows/windows/` | 固定版本的 Windows-MCP 依赖清单,以及 Windows `-Mode Check` / `-Mode Install` 引导脚本 |
| `.agents/skills/use-remote-windows/scripts/bootstrap_remote_windows.py` | Linux 端预检/准备/安装辅助脚本:管理 AweSun 会话、文件上传、探测恢复的转发、建立隧道与引导状态文件 |
| `.agents/skills/use-remote-windows/scripts/remote_windows.py` | 本地 MCP 适配器,经由 AweSun 转发连接 Windows-MCP,提供 `doctor`、`tools` 和 `call`,并可读取引导状态文件 |
| `.agents/skills/use-remote-windows/references/field-notes.md` | 现场观察约束、实现状态与实机验证记录 |
| `.agents/skills/use-remote-windows/tests/test_remote_windows.py` | 适配器离线单元测试与模拟 MCP 集成测试 |
| `.agents/skills/use-remote-windows/tests/test_bootstrap_remote_windows.py` | 使用伪 AweSun CLI 的 Linux 端引导辅助脚本离线测试 |
| `src/lib.rs` | 后端库导出与运行时 API(`Backend`、`BackendStatus`) |
| `src/backend.rs` | 组合根:实例锁、配置、引擎、看门狗、设置/启用事务与关闭 |
| `src/config.rs` | `AppConfig`(含 `feature_enabled`)、`Settings`(时延、键位、语言)、校验、规范键名与 `config.json` 首次创建/读写 |
| `src/error.rs` | 共享的 `BackendError` 类型 |
| `src/keys.rs` | 可绑定键白名单、W3C/旧短名解析与 Windows VK 映射 |
| `src/generator.rs` | kanata 生成器:点按/按住 CapsLock、带强制释放修复动作的虚拟键鼠标层,以及禁用时的直通配置 |
| `src/paths.rs` | 跨平台用户数据目录解析 |
| `src/logging.rs` | 本地 RFC 3339 文件日志、可执行文件目录回退、日志/追踪路径与诊断用有界尾部读取 |
| `src/instance.rs` | 基于操作系统文件锁的单实例保护 |
| `src/engine/mod.rs` | 引擎边界、编译期平台选择与 `LayerEvent` |
| `src/engine/windows.rs` | 内嵌 kanata、动态回环控制端口、确认式重载、根据钩子观察到的 CapsLock 松开修复卡层与 WebView2 焦点交接的层监督线程 |
| `src/engine/unsupported.rs` | 非 Windows 引擎占位 |
| `src/touchpad/mod.rs` | 唯一平台切口:`Touchpad` trait、`SyncOutcome`、编译期 `current()` |
| `src/touchpad/windows.rs` | Windows 11 精确式触摸板状态查询与 Ctrl+Win+F24 组合键控制 |
| `src/touchpad/unsupported.rs` | 非 Windows 触摸板占位 |
| `src/watchdog.rs` | 受管理的目标状态策略、settle 守卫、失败退避与最终关闭清理 |
| `src/webview_input.rs` | 聚焦 WebView2 的回退状态机与工作线程:毫秒级层/点击键处理、CapsLock 恢复、失焦交接、Chromium 压掉全局钩子时的鼠标输出注入,以及每次唤醒的 NDJSON 追踪 |
| `src/webview_input/sim.rs` | 仅测试使用的回退状态机确定性虚拟时钟仿真器、带覆盖度检查的模糊测试、不变量判定与失败缩小器 |
| `src/webview_trace.rs` | 回退工作线程的有界 JSON Lines 追踪效果与轮转文件写入器 |
| `etp-ffi/` | 仅 Windows 的 FFI 叶子:触摸板状态、组合键与 WebView2 回退注入、带 CapsLock 观察的退出组合键键盘拦截与隐藏控制台保护 |
| `app/Cargo.toml` | 产品包 `enable-touchpad`;Tauri 依赖只在 Windows 存在 |
| `app/src/main.rs` | 产品入口:版本参数、Windows Tauri 启动、非 Windows 占位 |
| `app/src/app.rs` | 本地化托盘菜单/工具提示、设置窗口、单实例回调、Tauri 命令(含聚焦 WebView2 的按键转发与失焦交接)、后端状态桥接与诊断剪贴板报告 |
| `app/tauri.conf.json` | 窗口、CSP、capability 与 bundle 配置 |
| `app/capabilities/settings.json` | 设置窗口订阅后端状态事件的最小权限 capability |
| `app/build.rs` | 仅 Windows 目标运行 `tauri-build` |
| `app/tests/cli.rs` | 产品二进制的 `--version` smoke test |
| `app/ui/` | Svelte 5 + TypeScript + Vite 中英文设置前端、Vitest 测试、ESLint/Prettier 配置 |
| `app/ui/src/lib/keyBridge.ts` | 纯函数式的聚焦 WebView2 捕获阶段按键路由:本地门槛、DOM 事件抑制、已转发点击键配对与合成 CapsLock 回显状态 |
| `app/ui/pnpm-lock.yaml` | 锁定的前端依赖图 |
| `assets/` | 应用图标与 logo 资产;包含启用空闲、暂停与鼠标层托盘图标的变体 |
| `tests/check-docs.sh` | 自检:文档镜像破坏时必须失败 |
| `Cargo.toml` | workspace、共享 `[workspace.package]`、workspace lint、release profile 与后端包 |
| `Cargo.lock` | 入库提交(二进制项目惯例) |
| `rust-toolchain.toml` | `channel = "stable"` + clippy/rustfmt 组件 |
| `justfile` | setup、fmt、test、UI recipes、run、checks、release 与 image 任务 |
| `deny.toml` | cargo-deny 策略:许可证 / 禁用项 / 通告 / 来源 |
| `githooks/pre-commit` | 快门:fmt、secrets、machete、docs、前端检查/构建、clippy;仅文档改动走两门路径 |
| `githooks/pre-push` | 重门:cargo audit、cargo deny、npm audit、前端测试、Rust 测试;携带 `v*` 标签时先跑发布审查 |
| `githooks/pre-tag` | 轻量发布审查:workspace 版本、产品版本继承、`Cargo.lock`、changelog 形状、干净工作区 / 标签不存在 |
| `githooks/docs-only` | 变更集分类器:只有 markdown 与 `docs/**` 走两门路径 |
| `githooks/check-docs` | 文档与代码对齐:命令、lint、配方、镜像、CI/release/前端接线 |
| `githooks/check-secrets` | 暂存区密钥扫描,CI 支持提交范围 |
| `.github/actions/rust-setup/action.yml` | composite Rust setup:工具链、缓存、cargo 工具、可选 `just` |
| `.github/actions/frontend-setup/action.yml` | composite Node/pnpm setup 与锁定前端安装 |
| `.github/actions/rust-gates/action.yml` | composite 门:`just verify` / `build-release` / `deps` / `image` |
| `.github/targets.json` | 发布与测试构建目标矩阵:Linux x86_64/arm64、macOS arm64/x86_64、Windows x86_64 |
| `.github/workflows/ci.yml` | CI:分类;密钥扫描;Rust/前端门;平台测试与 Windows Tauri clippy;workflow/hook lint;必需的 `full check chain` 门 |
| `.github/workflows/release.yml` | 推送 `v*` 标签 → 预检 → draft release + 五份归档/校验和 + 产品 SBOM + attestation + GHCR 镜像 → 受保护的发布 |
| `.github/workflows/test-build.yml` | 从共享目标配置手动触发任意 commit 的测试构建 |
| `.github/workflows/security.yml` | 每周/手动 cargo audit + cargo deny + pnpm audit;建议性的 Rust 与 pnpm 新鲜度 |
| `.github/dependabot.yml` | 每周分组的 actions、cargo 与 npm 依赖更新 |
| `AGENTS.md` | AI 编码代理(以及人类)的守则 |
| `HANDOFF.md` | 交接文档:当前状态、决策与开放事项 |
| `CONTRIBUTING.md` | 贡献指南 |
| `SECURITY.md` | 漏洞报告政策 |
| `LICENSE`(+ `LICENSE-MIT` / `LICENSE-APACHE`) | MIT OR Apache-2.0 |
| `Containerfile` | scratch 镜像;`BIN` 构建参数由 `just image` 提供 |
| `.dockerignore` | 镜像构建上下文:只含二进制与 `Containerfile` |
| `.editorconfig` | 跨编辑器格式基础 |
| `docs/` | 模块化文档(本目录) |

另见:[检查](checks.zh.md) · [Lint 策略](lint-policy.zh.md) · [发布](release.zh.md)

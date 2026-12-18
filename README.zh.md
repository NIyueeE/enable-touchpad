# enable-touchpad

> 按住 `CapsLock` 时临时恢复触摸板，快速点按它仍然正常切换 Caps Lock。

[![CI](https://github.com/NIyueeE/enable-touchpad/actions/workflows/ci.yml/badge.svg)](https://github.com/NIyueeE/enable-touchpad/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE)

[English](README.md) | [简体中文](README.zh.md)

`enable-touchpad` 是面向 Windows 11 的无界面后端，适合平时关闭触摸板、但偶尔
需要短暂使用它的人。按住 `CapsLock` 会进入触摸板层，三个配置键充当主要鼠标键；
层未激活时触摸板保持关闭。

本仓库是基于当前
[rust-agents-template](https://github.com/NIyueeE/rust-agents-template)
基础设施完成的后端迁移。托盘图标、设置窗口和光标徽标已移除；前端的技术栈与
框架正在重新考虑，之后单独设计。

> **平台：仅 Windows 11。** 需要精确式触摸板；其他目标会编译一个报告"后端
> 不可用"的占位程序。

## 后端范围

- **`CapsLock` 点按/按住** —— 快速点按发出正常的 Caps Lock 切换；按住超过配置
  的时延后进入触摸板层。
- **鼠标层** —— 层激活期间，三个配置键分别发出鼠标左、中、右键；层外按键保持
  原有行为。
- **触摸板状态** —— 看门狗让触摸板在层激活时开启、其余时间关闭。它查询
  Windows 11 官方精确式触摸板状态，只在状态需要变化时注入文档规定的
  Ctrl+Win+F24 驱动热键。
- **共享输入引擎** —— kanata 在进程内运行，负责点按/按住与层语义。低级键盘
  钩子在层激活期间吞掉鼠标键的自动重复。
- **编译期平台切口** —— 只有触摸板控制位于 `src/touchpad/`。每个目标只编译
  对应的一个实现，其余逻辑跨平台。
- **本构建不含界面** —— 没有托盘图标，也没有设置窗口；配置入口是下面描述的
  JSON 文件。

## 配置

首次运行会在 `%APPDATA%\enable-touchpad\config.json` 写入默认值：

```json
{
  "hold_delay_ms": 200,
  "left_click_key": "KeyQ",
  "middle_click_key": "KeyW",
  "right_click_key": "KeyE"
}
```

- `hold_delay_ms` 是点按/按住的阈值，单位为毫秒（50–1000）。
- 三个键字段接受 W3C `KeyboardEvent.code` 名称，也接受旧配置的短名。它们必须
  是合法且互不相同的按键；`CapsLock` 保留为层触发键。
- 缺少的字段使用默认值。非法文件会记录日志并在内存中回退到默认值，文件本身
  保持不变。
- 旧的 `feature_enabled` 与 `capslock_key` 字段会被忽略。修改后需重启后端。

## 环境要求与限制

- Windows 11 与精确式触摸板；通常需要以管理员身份运行，才能安装低级键盘钩子。
- 必须能够查询触摸板状态。查询不可用时，后端会记录原因并让看门狗停用，而不是
  盲目切换。
- 工具依赖系统/驱动绑定到 Ctrl+Win+F24 软开关的行为，本身不会禁用或卸载设备。
- Linux 与 macOS 产物只是模板跨平台流水线的占位程序，不是可用后端。

## 快速开始

```bash
git clone https://github.com/NIyueeE/enable-touchpad.git
cd enable-touchpad

# 每个 clone 一次：激活 hook + 安装缺失工具
just setup   # (或手动：git config core.hooksPath githooks)

cargo run
```

在 Windows 上以管理员身份启动。快速点按 `CapsLock` 切换 Caps Lock；按住达到
`hold_delay_ms` 后进入层，松开恢复正常行为。层外触摸板保持关闭。
`enable-touchpad --version` 打印版本；日志位于
`%APPDATA%\enable-touchpad\enable-touchpad.log`。

## 文档

| 文档 | 内容 |
|------|------|
| [docs/using-this-template.zh.md](docs/using-this-template.zh.md) | 从本模板派生新项目：改名清单 |
| [docs/checks.zh.md](docs/checks.zh.md) | 检查门、仅文档路径、分层 hook、CI |
| [docs/lint-policy.zh.md](docs/lint-policy.zh.md) | 每条 lint 与级别、放行规则 |
| [docs/release.zh.md](docs/release.zh.md) | 标签审查，以及归档、校验和与 GHCR 镜像 |
| [docs/structure.zh.md](docs/structure.zh.md) | 仓库里每个文件的用途 |
| [HANDOFF.md](HANDOFF.md) | 交接文档：当前工作状态、决策与开放事项 |
| [CONTRIBUTING.md](CONTRIBUTING.md) | 如何参与贡献 |
| [SECURITY.md](SECURITY.md) | 漏洞报告 |
| [AGENTS.md](AGENTS.md) | AI 编码代理（以及人类）的守则 |

`docs/` 下每个页面都有对应的 English 版本；README 也是中英成对。仓库元文件
（`AGENTS.md`、`HANDOFF.md`、`CONTRIBUTING.md`、`SECURITY.md`、`CHANGELOG.md`）
只提供英文。

## 项目说明

使用 stable 工具链上的 Rust 2024 edition（`rust-toolchain.toml` 声明
`channel = "stable"`）。本地开发通过 `git config core.hooksPath githooks`
（或 `just setup`）启用 hook，完整检查链用 `just check`。后端是库
（`src/lib.rs`）加一个薄的无界面二进制；平台相关模块通过 `cfg` 在编译期选择。
基础设施沿用 rust-agents-template：共享的 CI composite action、五目标发布
矩阵、先创建 draft 再发布的流程（含 SBOM 与 attestation）、GHCR 镜像，以及
`just verify` / `just deps` / `just build-release` / `just image` 配方。

## 许可

基于 MIT OR Apache-2.0 许可分发。详见 [`LICENSE`](LICENSE)。

© 2026 NIyueeE (100502009+NIyueeE@users.noreply.github.com)

# enable-touchpad

> 按住一个键，触摸板临时恢复；松开后，触摸板再次软关闭。

[![CI](https://github.com/NIyueeE/enable-touchpad/actions/workflows/ci.yml/badge.svg)](https://github.com/NIyueeE/enable-touchpad/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE)

[English](README.md) | [简体中文](README.zh.md)

`enable-touchpad` 是面向 Windows 11 的无界面后端，适合平时关闭触摸板、但偶尔
需要短暂使用它的人。它以库的形式内嵌 kanata，监听配置的层键，并让官方精确式
触摸板状态与该按键保持一致。

本仓库是基于当前
[rust-agents-template](https://github.com/NIyueeE/rust-agents-template)
基础设施完成的后端迁移。托盘图标、设置窗口和光标徽标已移除；前端的技术栈与
框架正在重新考虑，之后单独设计。

> **平台：仅 Windows 11。** 需要精确式触摸板；其他目标会编译一个报告"后端
> 不可用"的占位程序。

## 后端范围

- **内嵌层引擎** —— kanata 在进程内运行；按住层键会激活鼠标层，触摸板软开关
  由系统通过 `SendInput` 注入的 Ctrl+Win+F24 组合键完成。
- **状态看门狗** —— 周期读取官方触摸板状态，并用同一个软开关纠正，因此松开
  层键或外部改动都不会把触摸板留在错误状态。总开关保存在 `feature_enabled`
  中，关闭时把触摸板交还系统。
- **输入修正** —— 命名互斥体单实例保护，以及第二个低级键盘钩子：在鼠标层
  激活期间吞掉层键的自动重复。
- **本构建不含界面** —— 没有托盘图标，也没有设置窗口。配置入口是
  `%APPDATA%\enable-touchpad\config.json`，首次运行会写入默认值；修改后需
  重启后端。

## 环境要求与限制

- Windows 11 与精确式触摸板；通常需要以管理员身份运行，才能安装低级键盘钩子。
- 工具依赖系统/驱动绑定到 Ctrl+Win+F24 软开关的行为，本身不会禁用或卸载设备。
- 机器上没有该软开关时，后端会记录原因，看门狗保持静默。
- Linux 与 macOS 产物只是模板跨平台流水线的占位程序，不是可用后端。

## 快速开始

```bash
git clone https://github.com/NIyueeE/enable-touchpad.git
cd enable-touchpad

# 每个 clone 一次：激活 hook + 安装缺失工具
just setup   # (或手动：git config core.hooksPath githooks)

cargo run
```

在 Windows 上以管理员身份启动。按住 `CapsLock`（默认层键）启用触摸板，松开
后再次软关闭。`enable-touchpad --version` 打印版本；日志位于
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
（或 `just setup`）启用 hook，完整检查链用 `just check`。基础设施沿用
rust-agents-template：共享的 CI composite action、五目标发布矩阵、先创建
draft 再发布的流程（含 SBOM 与 attestation）、GHCR 镜像，以及 `just verify` /
`just deps` / `just build-release` / `just image` 配方。

## 许可

基于 MIT OR Apache-2.0 许可分发。详见 [`LICENSE`](LICENSE)。

© 2026 NIyueeE (100502009+NIyueeE@users.noreply.github.com)

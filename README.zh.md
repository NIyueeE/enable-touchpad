# enable-touchpad

> 按住 `CapsLock` 时临时恢复触摸板,快速点按它仍然正常切换 Caps Lock。

[![CI](https://github.com/NIyueeE/enable-touchpad/actions/workflows/ci.yml/badge.svg)](https://github.com/NIyueeE/enable-touchpad/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE)

[English](README.md) | [简体中文](README.zh.md)

`enable-touchpad` 是一个 Windows 11 托盘小工具,适合平时关闭触摸板、但偶尔
需要短暂使用它的人。按住 `CapsLock` 进入触摸板层,三个配置键充当鼠标键;
层未激活时触摸板保持关闭。快速点按仍然是正常的 Caps Lock 切换。

> **平台:仅 Windows 11。** 需要精确式触摸板。应用使用 Tauri 2 与 WebView2;
> Linux 与 macOS 构建的是诊断占位程序。

## 功能

- **点按/按住 `CapsLock`** —— 点按发出正常的 Caps Lock 切换;按住超过配置的
  时延后进入鼠标层。按住期间按下其他配置键会立即触发按住动作,而不是输入
  字符。
- **鼠标层** —— 层激活时,三个配置键分别发出左、中、右键。它们的自动重复
  不会重复注入:每次物理按下只通过虚拟键发出一次鼠标键按下,Windows 自动重复
  无法把按住变成连续的按钮按下,拖动因此保持平滑。
- **设置窗口前台聚焦** —— Windows 在 Chromium/WebView2 窗口位于前台时可能
  停止向全局低级键盘钩子投递事件。设置页在前台聚焦期间自行处理 `CapsLock`
  与配置的点击键,驱动同一层与鼠标按键输出。回退会在层打开时恢复系统
  CapsLock 切换状态,并在焦点离开时把仍按住的层交给全局钩子路径;其他窗口
  直接使用该路径。层状态或键位变化时,已转发的点击键按下与松开仍会成对
  转发,避免鼠标键一直保持按下。
- **触摸板归属** —— 看门狗让触摸板在层激活时开启、其余时间关闭。它读取
  Windows 11 官方精确式触摸板状态,只在需要纠正时发送文档规定的
  Ctrl+Win+F24 开关。引擎监督线程还会轮询当前层,在键盘钩子观察到
  `CapsLock` 松开时立即关闭触摸板,并强制释放卡住的鼠标层。
- **持久化的托盘总开关** —— 托盘菜单恰好三项:**启用**、**设置…**、**退出**
  (标签随界面语言切换)。禁用状态跨重启保持;`CapsLock` 恢复 Windows 原有
  行为,触摸板交还系统。托盘图标区分暂停、已启用空闲和鼠标层激活三种状态,
  工具提示同步报告状态。
- **设置实时生效** —— 设置窗口编辑按住时延、三个键位与界面语言。保存会原子
  写入 `config.json`,输入相关的改动会热应用,无需重启。状态胶囊实时跟随托盘
  启用开关与鼠标层活动。关闭窗口会隐藏到托盘。
- **诊断信息** —— 状态胶囊旁的复制按钮(以及致命错误页上的按钮)会把版本、
  运行状态、设置、日志路径和最近日志复制到剪贴板。不会自动上传;日志使用本地
  RFC 3339 时间戳。聚焦输入回退还会把回退按键码、状态变化与有序输出动作写入
  有界的 NDJSON 追踪文件
  `%APPDATA%\enable-touchpad\enable-touchpad-webview.ndjson`。
- **安全退出** —— 退出时关闭触摸板并停掉看门狗,即使层正被按住。第二次
  启动会聚焦已有窗口。

## 设置窗口

设置窗口使用 Tauri 2、Svelte 5、TypeScript、Vite,不引入 UI 组件库。Svelte
适合这个界面:有状态但很小,产物紧凑,并且通过 `svelte-check` 提供完整的
TypeScript 检查。窗口跟随系统明暗主题;默认根据 Windows 显示语言使用简体
中文或 English,标题区的语言选择器可以覆盖该默认。窗口通过按键捕获键位,并
显示校验、暂停、不可用和后端致命错误等状态。状态胶囊会区分已启用空闲和
鼠标层激活。

界面刻意保持精简与技术感:毫秒级的按住时延、显示它在 50–1000 ms 范围内位置
的刻度条,以及三个键帽。设置页不放总开关;该状态由托盘独占。

## 配置

`config.json` 位于 `%APPDATA%\enable-touchpad\`,首次运行时会以这些默认值创建:

```json
{
  "feature_enabled": true,
  "hold_delay_ms": 200,
  "left_click_key": "KeyQ",
  "middle_click_key": "KeyW",
  "right_click_key": "KeyE",
  "language": "auto"
}
```

- `feature_enabled` 是持久化的托盘开关。缺失时默认为 `true`;禁用会把触摸板
  交还 Windows。
- `hold_delay_ms` 是点按/按住的阈值,单位为毫秒(50–1000)。
- `language` 选择界面语言:`"auto"`(默认,跟随 Windows 显示语言)、`"zh"`
  或 `"en"`。中文显示语言使用简体中文,其他语言回退到 English。明暗主题
  跟随 Windows 应用主题,不单独持久化。
- 三个键字段接受 W3C `KeyboardEvent.code` 名称(如 `KeyQ`、`Digit7`、`F24`)
  或旧配置的短名。它们必须是合法且互不相同的按键;`CapsLock` 保留。加载时
  会把旧短名规范化为 W3C 规范名,因此界面和之后的保存使用同一种写法。
- 缺少的字段使用默认值。非法文件会记录日志并在内存中回退到默认值,文件本身
  保持不变。旧的 `capslock_key` 字段仍被忽略。
- 手动编辑文件会在下次启动时生效。实时修改请使用设置窗口或托盘。

## 环境要求与限制

- Windows 11 与精确式触摸板。低级键盘钩子通常需要以管理员身份运行。
- 必须能够查询触摸板状态。查询不可用时,后端会记录原因并停用触摸板纠正,
  设置窗口显示不可用警告,而不是盲目切换。
- 工具依赖系统/驱动绑定到 Ctrl+Win+F24 软开关的行为,本身不会禁用或卸载设备。
- 内嵌输入引擎是 kanata;LGPL 分发义务仍是发布前的开放事项(见 HANDOFF.md)。
- Chromium/WebView2 在前台聚焦时可能压掉全局低级键盘钩子;聚焦的设置页为
  `CapsLock` 与配置的点击键提供回退路径。由于该路径无法在 Windows 应用切换
  前拦截系统 CapsLock 切换,按住 `CapsLock` 时系统状态会在层打开前短暂切换,
  随后由回退切换回来。若按住期间焦点离开设置窗口,层会交给 kanata 的全局
  钩子路径。回退已经按下的鼠标键会保持到钩子观察到对应按键松开,`CapsLock`
  松开则结束交接。若焦点落在另一个 Chromium 窗口,该窗口仍可能压掉钩子,
  交接无法工作。
- Linux 与 macOS 产物只是共享发布矩阵产生的占位程序。

## 快速开始

前置条件:Rust stable(`rust-toolchain.toml` 中的 `channel = "stable"`)、
`just`、Node.js 22.12+、pnpm 11(`corepack enable pnpm` 即可)。如果 clone
没有配置 hook,`just setup` 会运行 `git config core.hooksPath githooks`。

```bash
git clone https://github.com/NIyueeE/enable-touchpad.git
cd enable-touchpad

just setup   # hook、cargo 工具与锁定的前端依赖
just run     # 构建 UI 并启动 Tauri 应用
```

在 Windows 上以管理员身份启动。快速点按 `CapsLock` 切换 Caps Lock;按住达到
`hold_delay_ms` 后进入层,松开恢复正常行为。`just check` 运行完整本地检查链,
`just verify` 运行确定性的 CI/release 检查链。`enable-touchpad --version`
会打印版本并退出;请在终端(或使用 debug 构建)查看输出。日志位于
`%APPDATA%\enable-touchpad\enable-touchpad.log`;设置里的复制按钮会收集最近
日志供排查使用。结构化回退追踪位于
`%APPDATA%\enable-touchpad\enable-touchpad-webview.ndjson`。

## 开发

仓库是一个 Cargo workspace:

- 根目录的 `enable-touchpad-backend` —— 平台无关后端库、配置、kanata 生成器、
  看门狗与运行时 `Backend` API;
- `etp-ffi` —— 唯一的 unsafe 边界,Windows 触摸板查询/组合键注入、退出组合键
  键盘拦截以及隐藏控制台保护;
- `app/` —— 产品包 `enable-touchpad`:Tauri 托盘/设置壳,以及 `app/ui` 下的
  Svelte 界面。

平台相关模块通过 `cfg` 在编译期选择;Tauri 依赖只在 Windows 存在,因此 app
在其他平台编译为占位程序。Rust 使用 stable 工具链与 2024 edition。workspace
启用 clippy `all`/`pedantic`,禁止 `unwrap_used`/`expect_used`/`dbg_macro`,
并在 FFI 叶子 crate 之外禁止 `unsafe_code`。UI 使用严格 TypeScript、
`eslint` `strictTypeChecked` 加 `eslint-plugin-svelte`、`svelte-check` 与
Prettier,任何警告都不允许。`just check` 与 CI 同时守护两个生态。

聚焦 WebView2 的回退由 `src/webview_input/sim.rs` 中仅测试使用的确定性虚拟
时钟仿真器覆盖:常规测试会搜索 4,096 组生成的页面/钩子/焦点/层/定时器事件
序列,检查鼠标键、层、交接与静止后状态不变量。忽略的
`simulated_fallback_survives_deeper_fuzzing` 测试会搜索 65,536 个种子,并在
失败时打印缩小后的复现序列。

基础设施沿用
[rust-agents-template](https://github.com/NIyueeE/rust-agents-template):
分层 hook、五目标发布矩阵、先 draft 再发布的流程(含 SBOM 与 attestation)、
GHCR 镜像,以及 `just verify` / `just deps` / `just build-release` /
`just image` 配方。

## 文档

| 文档 | 内容 |
|------|------|
| [docs/using-this-template.zh.md](docs/using-this-template.zh.md) | 从本模板派生新项目:改名清单 |
| [docs/checks.zh.md](docs/checks.zh.md) | 检查门、仅文档路径、分层 hook、CI |
| [docs/lint-policy.zh.md](docs/lint-policy.zh.md) | Rust 与前端 lint、放行规则 |
| [docs/release.zh.md](docs/release.zh.md) | 标签审查、归档、校验和与 GHCR 镜像 |
| [docs/structure.zh.md](docs/structure.zh.md) | 仓库里每个文件的用途 |
| [HANDOFF.md](HANDOFF.md) | 交接文档:当前工作状态、决策与开放事项 |
| [CONTRIBUTING.md](CONTRIBUTING.md) | 如何参与贡献 |
| [SECURITY.md](SECURITY.md) | 漏洞报告 |
| [AGENTS.md](AGENTS.md) | AI 编码代理(以及人类)的守则 |

`docs/` 下每个页面都有对应的 English 版本;README 也是中英成对。仓库元文件
(`AGENTS.md`、`HANDOFF.md`、`CONTRIBUTING.md`、`SECURITY.md`、`CHANGELOG.md`)
只提供英文。

## 许可

基于 MIT OR Apache-2.0 许可分发。详见 [`LICENSE`](LICENSE)。

© 2026 NIyueeE (100502009+NIyueeE@users.noreply.github.com)

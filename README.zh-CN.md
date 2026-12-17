# Glui

[English](README.md) | 简体中文

用 [Gleam](https://gleam.run/) 编写原生桌面应用的 GUI 框架：保留 Elm 架构，提供编译时响应式更新，并由 Rust 运行时驱动。

经过补丁扩展的 Gleam 编译器（`gluic`）直接将类型检查后的 Gleam 模块编译为紧凑的 `GLUI v8` 字节码、静态界面模板与内嵌资源。在桌面端，Rust 运行时（`glui`）负责事件、布局、文本排版、GPU/CPU 渲染、无障碍语义和沙箱化平台服务，无需浏览器、JavaScript 引擎、Erlang 或 BEAM。同一套核心运行时也编译到 WebAssembly（`glui-runtime-web`），用于浏览器 Showcase 和在线 Playground。

> **安全提示**：`.glui` 包是可执行程序，不是安全的数据交换格式；请只运行可信构建。详见 [Effects, Permissions & Extensions](docs/effects-and-security.md) 与 [SECURITY.md](SECURITY.md)。

## 核心特性

- **Elm 架构 + 编译时响应式更新**：用普通 Gleam 编写 `init`、`update` 和 `view`，无需声明 Signal 或维护依赖数组。编译器自动提取模板、`Derived` 派生槽位、`Branch` 分支、`Keyed` 列表行与跨函数字段读取摘要，仅重算受影响的绑定（见 [Compile-Time Reactivity](docs/reactivity.md)）。
- **原生桌面渲染与无障碍**：默认使用直出交换链的 `wgpu-gui` GPU 渲染器，自动回退到 `vello-gpu` 或带脏区域跟踪的 CPU 渲染器；内置 AccessKit 无障碍语义、IME 输入法支持以及连续曲率圆角（`corners_continuous`）。
- **基于权限清单的平台能力**：通过 `pub const permissions` 声明沙箱文件系统、内置 SQLite、HTTP/SSE/传输、剪贴板、通知、文件选择器、多窗口、原生菜单、系统托盘、全局快捷键、文件拖放，以及显式授权的 `host` / `sidecar` 扩展（见 [Effects, Permissions & Extensions](docs/effects-and-security.md)）。
- **类型安全的 Fluent 多语言**：使用 `glui i18n` 从 `.ftl` 文件生成带类型签名的 Gleam 消息模块，内置 CLDR 基数/序数复数规则、本地化数字格式和自动 RTL 布局（见 [Internationalization](docs/i18n.md)）。
- **内置开发与测试工具**：支持热重载的 `dev` 模式、实时节点检查器与 64 帧时间旅行回放（`F12`–`F6`）、本地只读 IPC 检查器、带 AccessKit 和像素断言的无头 `.smoke` 测试，以及帧阶段性能分析（见 [Testing, Debugging & Performance](docs/testing-and-debugging.md)）。
- **单文件打包与 Web 目标**：支持导出独立可执行文件及各平台安装包（`bin`、`exe`、`app`、`appimage`、`deb`、`rpm`）与签名（见 [Build, Install & Distribute](docs/distribution.md)），也支持编译为浏览器可运行的 Web Showcase / Playground（见 [Web Showcase & Playground](docs/web.md)）。

## 快速开始

### 方式一：使用预编译 SDK（Linux x86_64）

预编译 SDK 发布在 [GitHub Releases](https://github.com/hewel/glui/releases)（目前先提供 Linux `x86_64`，macOS 与 Windows 可通过下方源码方式构建）。安装和使用预编译 SDK 不需要 Rust、Cargo、Erlang 或 Node.js：

```sh
curl -fsSL https://github.com/hewel/glui/releases/download/v0.3.0-rc.1/install.sh | sh -s -- --version v0.3.0-rc.1
# 重启终端（或执行安装脚本提示的 source 命令）后运行：
glui new counter-app
cd counter-app
glui test
glui dev
```

安装脚本会自动校验 `SHA256SUMS`，并为常见 Shell（`bash`、`zsh`、`fish`、`sh`/`dash`/`ash`、`ksh`、`csh`/`tcsh`、`nu`）自动配置 `PATH`（传入 `--no-modify-path` 可跳过）。手动校验、`--pre` / `--version` / `--force` 及离线安装方式见 [Build, Install & Distribute](docs/distribution.md)。

### 方式二：从源码运行

从源码构建需要 Rust、Cargo、系统原生编译环境、常见 Shell 工具（`curl`、`tar`、`patch`），以及首次构建时下载已锁定的 Gleam 源码（`compiler/gleam.lock`）与依赖所需的网络。Linux 还需要安装 `pkg-config`、`libxkbcommon-dev`、`libwayland-dev`、`libdbus-1-dev`、`libfontconfig1-dev` 和常用系统字体。

在仓库根目录执行 `./glui` 会自动编译编译器与运行时，默认指向 `examples/`（默认入口为 `todos`）：

```sh
./glui run --entry showcase
./glui dev --entry data
./glui test --entry kanban
./glui snapshot canvas.png --entry canvas
```

要基于独立的 [templates/starter/](templates/starter/) 创建新项目（不会复制整个示例工程）：

```sh
./glui new counter-app
cd counter-app
../glui dev
```

`run`、`dev`、`preview`、`bench` 和 `package` 默认使用优化后的 release 运行时（`dev` 模式仍支持热更新和调试）。原生窗口默认优先使用 `wgpu-gui` 硬件加速并自动回退；设置 `GLUI_RENDERER=cpu` 可强制软件渲染，源码构建时设置 `GLUI_GPU=0` 可不包含 GPU 后端。

## 第一个组件

运行 `glui new counter-app` 与 `glui dev` 后，修改 `src/main.gleam` 中的 `view`（保留生成的 `Model`、`Msg`、`init` 和 `update`）：

```gleam
pub fn view(model: Model) -> glui.Node(Msg) {
  glui.column([
    glui.text(int.to_string(model.count)),
    action("增加", Increment),
    action("减少", Decrement),
    action("归零", Reset),
  ])
  |> glui.style([s.gap(3), s.p(6), s.bg(0xf3f5f0)])
}

fn action(label: String, msg: Msg) -> glui.Node(Msg) {
  glui.button(label)
  |> glui.on_click(msg)
  |> glui.style([
    s.h(10),
    s.px(4),
    s.rounded_px(8),
    s.text_color(0xffffff),
    s.bg(0x235c50),
    s.hover([s.bg(0x184638)]),
  ])
}
```

- `init` 提供初始 `Model`，`update(model, msg)` 返回新模型（需要副作用时返回 `#(Model, effect.Effect(Msg))`），`view(model)` 描述界面。
- 组件就是返回 `glui.Node(msg)` 的普通 Gleam 函数。
- 网格工具以 4 个逻辑像素为单位（例如 `s.p(6)` 为 24px），`*_px` 直接指定逻辑像素；`s.w_percent(100)` 按父级宽度计算，`s.grow()` 分配剩余空间；动态列表使用带稳定键的 `glui.keyed_list` / `glui.keyed_list_by`。
- 开发模式下保存文件会增量重编译；若模型结构不变、不含闭包且无待完成任务则保留状态，否则重新初始化。
- 使用 `glui check` 同时校验类型和原生后端支持，用 `glui lsp` 接入编辑器，用 `glui diagnostics` 输出结构化 JSON 诊断，用 `glui preview` 启动实时预览。

## 示例一览

用 `./glui run --entry <入口名>` 运行以下 12 个[示例](examples/src/)中的任意一个，或用 `./glui test` 执行全部[烟雾测试](examples/test/)。

| 入口 | 演示内容 |
| --- | --- |
| `showcase` | 交互体验 `glui_shadcn` 组件库，切换浅色、深色和高对比度主题，按 `Ctrl+K` 跳转到指定章节。 |
| `counter` | 通过极简计数器了解 Elm 的模型、视图与更新（MVU）循环。 |
| `todos` *（默认）* | 管理任务，体验本地持久化和带键列表的响应式更新。 |
| `editor` | 分栏编辑和预览 Markdown 笔记，切换主题，用 `prevent_close` 防止未保存的修改丢失。 |
| `data` | 通过虚拟化 DataGrid、表格（Table）、列表（List）和树视图（Tree）浏览十万行数据。 |
| `kanban` | 在任务看板的各列之间拖放卡片，调整分栏大小。 |
| `canvas` | 在交互式矢量画布上对比弹簧动画和补间动画。 |
| `desktop` | 体验原生系统菜单、托盘、全局快捷键、剪贴板、文件选择器和通知。 |
| `motion`、`motion_flip`、`motion_layout`、`motion_overlays` | 体验声明式过渡、带键列表 FLIP 重排、折叠/展开布局动效与退场浮层动画。 |

[Web Showcase & Playground](docs/web.md) 收录了其中七个兼容浏览器的核心示例，并用 `starter` 替代仅限桌面端的 `desktop` 及独立动画测试样例。

## SDK 模块索引

Gleam SDK 分为三层，由两个包提供。[核心层](packages/glui/src/)提供节点与工具；同一包中的[无样式原语](packages/glui/src/glui/headless/)（26 个模块）负责键盘交互、焦点管理与无障碍语义。可选的独立包 [glui_shadcn](packages/glui_shadcn/src/glui_shadcn/) 复用这些交互行为，提供 45 个无障碍预设组件（外加 `layout`、`markdown`、`theme`、`tokens`、`typography`），内置语义化设计令牌、主题预设、ADT 变体、插槽样式与声明式过渡动画。

| 分类 | 模块 |
| --- | --- |
| 核心与样式 | [`glui`](packages/glui/src/glui.gleam) · [`glui/style`](packages/glui/src/glui/style.gleam) · [`glui/theme`](packages/glui/src/glui/theme.gleam) |
| 定位、虚拟化与解析 | `glui/anchor` · `glui/data`（视口与分页计算）· `glui/markdown`（CommonMark 解析器） |
| 表单数据 | `glui/validation` · `glui/rows` · `glui/date` · `glui/time` · `glui/color` |
| 无样式基础模块（`glui/headless/`） | `part`、`collection`、`navigation`、`typeahead`、`disclosure`、`presence`、`layer`、`ui` |
| 无样式控件 | `checkbox`、`switch`、`toggle`、`collapsible`、`radio_group`、`tabs`、`toggle_group`、`slider`、`accordion` |
| 无样式浮层与选择控件 | `tooltip`、`popover`、`dialog`、`toast`、`select`、`menu`、`menubar`、`combobox`、`command` |
| 预设样式（`glui_shadcn/`） | `tokens`、`theme`、`button`、`field`、`select`、`dropdown_menu`、`date_picker`、`data_grid`、`markdown` 等 |
| 媒体、图形与富文本 | [`glui/assets`](packages/glui/src/glui/assets.gleam) · [`glui/canvas`](packages/glui/src/glui/canvas.gleam) · [`glui/gestures`](packages/glui/src/glui/gestures.gleam) · [`glui/motion`](packages/glui/src/glui/motion.gleam) |
| 副作用、平台与工具 | [`glui/effect`](packages/glui/src/glui/effect.gleam) · [`glui/subscription`](packages/glui/src/glui/subscription.gleam) · [`glui/native`](packages/glui/src/glui/native.gleam) · [`glui/window`](packages/glui/src/glui/window.gleam) · [`glui/i18n`](packages/glui/src/glui/i18n.gleam) · [`glui/json`](packages/glui/src/glui/json.gleam) · [`glui/iterator`](packages/glui/src/glui/iterator.gleam) |

## 文档导航（英文）

详细专题文档统一使用英文维护，避免多处重复与漂移：

| 文档 | 内容 |
| --- | --- |
| [Getting Started](docs/getting-started.md) | 预编译 SDK 安装或源码构建、`glui new` 脚手架、`dev` 热重载、`.smoke` 测试与单文件打包 |
| [Architecture](docs/architecture.md) | `GLUI v8` 编译管线、工作区 crate 分工、编译器补丁、本地验证与上游 Gleam 升级 |
| [Components](docs/components.md) | 依赖配置、组件状态管理、外观定制、带键列表与迁移指南 |
| [Compile-Time Reactivity](docs/reactivity.md) | 模板、`SubTemplate`、`Derived` 槽位、`Branch`/`Keyed`、字段读取摘要、运行时调度与 `glui dump` |
| [Effects, Permissions & Extensions](docs/effects-and-security.md) | Effect 与订阅、权限清单与 `"host:<namespace>"`、沙箱存储、`HostRegistry` 命令/流、`HostedSurface`（`glui.surface`）、`sidecar` 与定制运行时扩展 |
| [Internationalization (i18n)](docs/i18n.md) | `glui i18n` Fluent（`.ftl`）代码生成、CLDR 复数规则、数字格式与 RTL 支持 |
| [Testing, Debugging & Performance](docs/testing-and-debugging.md) | 检查器快捷键、时间旅行、快照导出、IPC 检查器、`.smoke` 测试、渲染后端、`GLUI_PERF` 与环境变量 |
| [Web Showcase & Playground](docs/web.md) | `glui-runtime-web`、WASM 编译器 Worker、CodeMirror 6 Playground、一致性测试与 Web 能力边界 |
| [Build, Install & Distribute](docs/distribution.md) | 预编译 SDK 安装、`glui toolchain`、安装包构建（`bin`/`exe`/`app`/`appimage`/`deb`/`rpm`）、签名与 Hex 导出 |

## 参与贡献、安全与许可证

- **参与贡献**：见 [CONTRIBUTING.md](CONTRIBUTING.md)（开发环境依赖、测试命令与 PR 检查项）。
- **安全说明**：见 [SECURITY.md](SECURITY.md)（信任边界与漏洞私密报告方式）。
- **许可证**：采用 [Apache License 2.0](LICENSE) 开源协议。补丁版编译器 `gluic` 基于上游 [Gleam](https://github.com/gleam-lang/gleam)（同为 Apache-2.0），预编译 SDK 分发包内同时附带两者的许可证文本。

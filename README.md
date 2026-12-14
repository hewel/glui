# Glui

用 Gleam 写桌面应用，用 `glui.style` 和 `glui/style` 设置样式。原生编译器从 Gleam 的类型检查结果生成 `.glui`，由 Rust 运行时负责事件、布局、文字、绘制和系统服务。应用无需浏览器、JS、Erlang 或 BEAM。`.glui` 是程序，不是安全的数据交换格式；只运行可信构建。

[仓库架构与验证流程](docs/architecture.md)介绍 `crates/`、`compiler/` 和 `scripts/` 的分工。示例位于 [examples/](examples/)，默认入口是 `todos`。`new` 使用独立的 [templates/starter/](templates/starter/)，不会复制整个示例项目。

## 运行示例

安装见[工具链与发布](docs/distribution.md)。从源码开发需 Rust、Cargo、系统原生构建环境，以及首次下载已锁定的 Gleam 源码和依赖所需的网络。Linux 还需要 `pkg-config`、XKB、D-Bus 和常用字体。使用仓库根目录的命令：

```sh
./glui run --entry gallery
./glui dev --entry grid
./glui test --entry kanban
./glui snapshot design.png --entry design
```

`run`、`dev`、`preview` 和 `package` 默认使用优化后的运行时，开发模式仍支持热更新和调试。首次编译会慢一些。原生窗口默认优先使用硬件 GPU，不可用时自动切换到 CPU。要对比软件渲染，用 `GLUI_RENDERER=cpu ./glui run --entry grid`；要从源码构建不含 GPU 后端的运行时或 SDK，设置 `GLUI_GPU=0`。

| 入口 | 可以尝试的操作 |
|---|---|
| `gallery`、`studio` | 更换主题、校验动态表单、用 Ctrl+K 搜索命令 |
| `grid`、`kanban` | 用 End 跳至第十万行、调整列宽、拖动卡片或键盘排序 |
| `design`、`assets` | 在画布上平移与缩放、切换图表、比较嵌入图片和字体 |
| `files`、`markdown` | 管理各自的应用目录、编辑 Markdown、恢复草稿 |
| `api`、`database` | 发送 HTTP 请求、执行 SQLite 语句并浏览分页结果 |
| `desktop`、`locale` | 多窗口、系统菜单与快捷键、RTL、对比度、无障碍 |
| `devtools`、`recovery` | 浏览调试快照、回放更新、验证出错后可继续操作 |

## 第一个组件

运行 `glui new counter-app`，进入项目后执行 `glui dev`。修改 `src/main.gleam` 的 `view`，保留生成的 `Model` 和 `Msg`：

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
    s.h(10), s.px(4), s.rounded_px(8),
    s.text_color(0xffffff), s.bg(0x235c50),
    s.hover([s.bg(0x184638)]),
  ])
}
```

`init` 提供初始值，`update(model, message)` 返回新值，`view` 描述这个值对应的界面。组件就是返回 `glui.Node(msg)` 的函数。一个网格单位为 4 个逻辑像素，`*_px` 直接指定逻辑像素。`s.w_percent(100)` 按父级宽度计算；`s.grow()` 把剩余空间分给子项。动态列表用 `glui.keyed_list`，键在同级中唯一且不随排序变化。

保存文件后，开发窗口会重新编译更改的模块。模型结构相同、不含闭包且没有待完成的任务时保留状态；不兼容时重新初始化。打开的编辑器可以拒绝丢弃未保存内容。`glui check` 同时检查类型和原生后端是否支持你的代码。编辑器使用 `glui lsp`，原生专属诊断使用 `glui diagnostics`（错误位置为从零开始的行号和 UTF-16 列号），实时预览用 `glui preview`。

## SDK 入口

- [基础节点、事件与受控输入](packages/glui/src/glui.gleam) · [组件库](packages/glui/src/glui/components.gleam) · [样式](packages/glui/src/glui/style.gleam) · [主题](packages/glui/src/glui/theme.gleam)
- [浮层和定位](packages/glui/src/glui/overlay.gleam) · [表单](packages/glui/src/glui/forms.gleam) · [日期、时间、颜色](packages/glui/src/glui/forms/pickers.gleam) · [表格、树和虚拟化](packages/glui/src/glui/data.gleam) · [手势](packages/glui/src/glui/gestures.gleam)
- [画布](packages/glui/src/glui/canvas.gleam) · [动画](packages/glui/src/glui/motion.gleam) · [图片、图标和字体](packages/glui/src/glui/assets.gleam) · [多语言](packages/glui/src/glui/i18n.gleam)
- [Effect](packages/glui/src/glui/effect.gleam) · [订阅](packages/glui/src/glui/subscription.gleam) · [原生服务](packages/glui/src/glui/native.gleam) · [窗口](packages/glui/src/glui/window.gleam) · [JSON](packages/glui/src/glui/json.gleam)

### 从纯组件到原生任务

参考[随手记](examples/src/notepad.gleam)。需要 I/O 时，把 `init` 和 `update` 的返回值都改为 `#(Model, effect.Effect(Msg))`。`effect.none()` 不启动任务；`effect.read_file("notes.txt", Loaded)` 把 `Result(String, effect.Error)` 交给消息构造器 `Loaded`。处理完成消息时检查当前文档或版本，避免旧请求覆盖后来的修改。`effect.named` 可替换同名任务，`effect.cancel` 不会回滚已生效的写入，也不保证关闭系统对话框。`subscriptions(model)` 描述现在需要收到的计时器、文件和平台事件。

在入口显式声明 `pub const permissions = ["filesystem", "database"]`，或 `pub const permissions: List(String) = []` 拒绝所有可选能力。没有声明的旧应用默认具备 `filesystem`、`network`、`clipboard`。其他可选能力是 `database`、`notifications`、`file_picker`、`open_links`、`menu`、`tray`、`global-shortcut`、`file_drop`。这些声明用于限制运行时提供的接口，不能替代 OS 进程隔离或应用签名。文件和数据库按项目、入口分区；用户选择或拖入一个路径并不授予任意绝对路径读写权限。用 `GLUI_DATA_DIR` 指向独立目录可切换数据根目录。

两种本地扩展都必须显式授权，请只运行可信应用。`host` 允许 `effect.host` 调用 Rust 宿主用 `glui::HostRegistry::register` 注册的操作；将注册表传给 `glui::run`、`glui::smoke` 或 `glui::cli`。标准运行时没有预注册操作。`sidecar` 允许 `effect.sidecar` 直接启动 `GLUI_SIDECAR_DIR` 中的本机可执行文件（Windows 自动加 `.exe`），无需 Cargo。请使用应用不可写的专用目录，仅放入可信助手；助手以当前用户权限运行，不受应用权限清单限制。名称只允许 1–64 个 ASCII 字母、数字、`-` 或 `_`，不支持脚本或符号链接。助手从标准输入读取 UTF-8 至 EOF，向标准输出写回 UTF-8 并以 0 退出；超时范围为 1–120000 毫秒。两种接口的请求正文和回复各限 10 MiB。

普通应用不需要注册 Rust 函数。维护定制运行时时，纯计算模块使用编译期注册，不从 `.glui` 读取动态库或符号名。可参考 Markdown：在 `glui/effect` 中声明带类型的请求和回调、在编译器 `EFFECT_TYPES` 校验构造器顺序和参数数目、在主机解码请求并通过 `workers::Module::register` 绑定 Rust 参数、函数、回复编码器与大小预算。只传递拥有所有权的数据，不把 VM、窗口或 Gleam 回调送到后台线程。涉及设备或存储的服务另走带权限的任务队列。

### 调试、测试与兼容性

在 `dev` 窗口按 F12 查看当前节点，F6 切换节点，F7 查看脏绑定和 CPU 重绘区域。F10/F9 后退和前进，F8 或 Esc 返回实时状态。回放不重新执行 Effect，也不会撤销已写入的数据。历史最多保留 64 帧、约 16 MiB；遇到不可估算或过大的模型仅保留当前帧。普通运行可以设置 `GLUI_INSPECT=1`。设置 `GLUI_REPORT_DIR` 可在本地保留最近的错误报告。

用 `./glui inspect --entry gallery` 导出 JSON，运行 `./glui run --entry devtools` 后粘贴。要让调试器自动读取 F11 导出的快照，在两个终端设置相同的 `GLUI_DATA_DIR`，并在启动被调试应用前设置 `GLUI_TRACE_FILE="$GLUI_DATA_DIR/glui_examples.devtools/files/trace.json"`。导出包含控件标识、样式、代码位置及模型摘要，不是完整模型序列化；避免把密钥或个人信息放在控件 ID 中。

`glui test` 逐个执行 `test/<入口>.smoke`，每次使用隔离的数据目录；`restart` 在同一目录重新启动。示例见[计数器](examples/test/counter.smoke)、[数据库](examples/test/database.smoke)、[拖放](examples/test/kanban.smoke)。`snapshot PATH` 写入 PNG，`matches FILE` 与场景目录下的基准图逐像素比较；文字截图要固定字体和平台。

`input_at body | hello` 替换全文，`key body | Enter` 在多行输入框中换行，在单行输入框中提交。`key` 也支持 `Shift+Tab`、`Ctrl+Z` 等组合键。可直接断言语义状态，无需截图：

```text
a11y Button | 保存 | disabled=false
a11y_focused MultilineTextInput | 正文 | value=hello\n
selection body | 6..6
scroll_pos list | 0,40
```

角色使用 AccessKit 名称；角色或名称可用 `*` 匹配任意值。可追加 ` | expanded=true`、` | selected=false` 或 ` | focused=true` 等条件。选区为 UTF-8 字节偏移 `锚点..光标`，滚动位置为逻辑像素 `x,y`。

用 `GLUI_PERF=1 ./glui run --entry grid` 打开真实窗口，滚动、点击或输入后正常关闭。每 120 帧输出本批 P50、P95；切换后端或关闭时另报首帧耗时、其后最近 2048 帧的 P50、P95、P99、最大值、各阶段耗时和跳帧、回退统计。`frame_ms` 从准备绘制到渲染器返回；`input_ms` 从收到触发重绘的首个输入算到同一终点，包含事件处理、等待重绘和重试时间。两者都不测屏幕实际亮起时间。`GLUI_PERF=json` 将统计按行以 JSON 输出到标准错误，时间单位为微秒。`bench` 测预热后 15 帧的 CPU 离屏绘制，报告 P95 和各阶段中位数。

支持管线缓存的 Vulkan 设备会在用户缓存目录的 `glui/pipelines` 下保存编译结果，供下次启动复用。`GLUI_PERF=1` 会显示读取的缓存大小和管线初始化耗时。缓存可以删除；缺失、损坏或不可写不会禁用 GPU。

透明窗口需要兼容的 GPU 和桌面合成器。托盘、原生菜单和全局快捷键依赖当前桌面服务。Wayland 窗口位置由合成器管理。

SDK 0.2 使用 GLUI v4。编译器、运行时与 `glui` 保持同一发行版本；升级后重新编译所有 `.glui`，不要混装构造器 ABI。`compiler/gleam.lock` 固定上游版本和摘要。更换上游请先运行 `./scripts/check-compiler.sh VERSION SHA256`，只有原生场景及 Erlang 参考输出一致时才会更新固定版本。正式发布前还需在目标系统验证安装器、签名和桌面功能，见[分发说明](docs/distribution.md)。

# Ibex Gallery

在仓库根目录选择一个前端。每条命令只打包所选入口，打开同一套原生组件示例，不需要 `gui-bench`、浏览器或本地服务器。

```sh
./run.sh --gallery effect
./run.sh --gallery solid
./run.sh --gallery lui
```

需要 Bun、Rust、`tar`、`patch` 和宿主引用的 `../../js-runtime/ibex`。Effect UI 需要已安装依赖的 `../../ui`；Solid 使用仓库的 `bun.lock`；Lui 需要 Gleam ≥ 1.14 和 `../../lui`。中文使用系统字体。

`run.sh` 自动运行 `bun ./build.mjs` 的相应入口。首次直接使用 Cargo 前也要先运行 `bun ./build.mjs`，为 Blitz 0.3.0-beta.7 准备[本地补丁](../../native-patches.mjs)。构建优先使用缓存的发布包，缺失时从 crates.io 下载，校验 SHA-256 后在 `build/` 下解包并应用补丁，不改 Cargo 缓存。

[Effect UI](effect.ts) 用消息和 `Component.define`，[Solid](solid.ts) 用信号和 `mapArray`，[Lui](../../adapters/lui/src/gallery.gleam) 用 Gleam 的 `Model`、`Msg` 与 `component.simple`。三端使用同一份 [样式](gallery.css)，由各自的视图和事件处理程序驱动海报，不是三张静态截图。

- **基础控件**：用原生单选框选择波形、阶梯或山峰，用复选框切换圆角。步进器每次增减 4 条，范围 4–32。进度条和海报同步变化。展开「更多选项」可反转海报配色。
- **色彩列表**：按中文名称或十六进制色值过滤，试试 `朱砂`、`#b43d` 和无匹配项。过滤让原列表回到顶部，不取消选色。点「清空」会把焦点还给搜索框；在搜索框按 `Escape` 可清空非空查询，输入法组词期间不拦截。反转顺序会复用色块节点。
- **文字排版**：输入标题，切换字号、对齐方式和字重。换页保留编辑结果。深色模式只改变编辑器；「全部重置」恢复初始海报、主题、搜索和第一页。

## 原生检查

```sh
for ui in effect solid lui; do
  GALLERY_CAPTURE="build/gallery-$ui" ./run.sh --gallery "$ui" --smoke || exit 1
done
magick -size 1040x652 -depth 8 rgba:build/gallery-effect/controls-1040x652.rgba build/gallery-effect.png
```

`--smoke` 不打开窗口。它通过 Blitz 指针、键盘、IME 和滚动事件操作界面，检查受控选中态、边界禁用、预编辑和占位文字、列表与行的身份、滚动复位、输入焦点、空结果、跨页状态、重置和卸载。`GALLERY_CAPTURE` 可省略；指定目录才会用 Vello CPU 保存三个页签和窄窗口的 RGBA 帧，尺寸见文件名。这个检查不覆盖窗口管理器、系统输入法候选框或 GPU 呈现。

## 制作时发现的不足与修复

| 原有问题 | 现在的用法与边界 |
| --- | --- |
| 中文分词缺少模型 | Gallery 自动启用 `complex-scripts`。其他应用可单独用 `cargo run --locked --features complex-scripts`，默认基准不加载该模型。 |
| Lui 布尔值大小写导致样式失效 | 用 `ibex_blitz.data_bool`、`aria_bool` 写小写 `true` / `false`。`disabled` 等 HTML 存在型属性仍用专用布尔构造器。 |
| 空输入框没有提示语 | 原生文本框用独立布局绘制 `::placeholder`，可用 `:placeholder-shown` 选中。提示不进入值或选区，预编辑时隐藏。保留可见标签。 |
| 过滤需重建滚动区，滚动数据不全 | `scroll` 提供 `top`、`left`、`scrollHeight`、`scrollWidth`、`clientHeight`、`clientWidth`。布局后执行 `scrollTo`（非负整数 CSS 像素）、`scrollIntoView` 或 `focus`。视图也可用 `blitz:scroll-reset`、`blitz:scroll-into-view`、`blitz:focus`，仅在非空值首次出现或改变时触发；空字符串也是有效请求。 |
| 控件只能写 HTML 属性 | 用 Effect 的 `h.input.value()` / `.checked()`、Solid 的 `value` / `checked` 或 Lui 的 `html.value` / `html.checked` 绑定当前值。文本听 `input`，单选和复选听 `change`。模型拒绝编辑时宿主恢复旧值；移除绑定时清空或取消选中并解除控制。 |
| 键盘、指针、焦点和默认动作不可控 | [事件表](../../host/events.ts)列出键盘、点击坐标、指针、捕获与焦点事件。`preventDefault: true` 表示处理后取消，`"always"` 表示无条件取消；Lui 对应 `PreventOnHandled`、`PreventAlways`。`pointerdown` 可请求 `capturePointer`。同步决策先于默认动作，节点变更等原生分发结束后再执行。分类仍用按钮，不宣称完整 ARIA Tab 行为。 |
| 三端接口及样本容易漂移 | [Effect](../../adapters/effect.ts) 提供有类型的标签和事件，[Solid](../../adapters/solid.ts) 支持在静态子节点之间插入响应式函数，[Lui](../../adapters/lui/src/ibex_blitz.gleam) 使用类型化载荷与原生偏移量助手。只编辑 [inks.json](inks.json)，打包时生成 TypeScript 和 Gleam 常量。 |

# Ibex Gallery

在仓库根目录选择一个前端。每条命令只打包所选入口，打开同一套原生组件示例，不需要 `gui-bench`、浏览器或本地服务器。

```sh
./run.sh --gallery effect
./run.sh --gallery solid
./run.sh --gallery lui
./run.sh --gallery react
```

需要 Bun、Rust、`tar`、`patch` 和宿主引用的 `../../js-runtime/ibex`。四端共用 `../../lui/packages/lusx-ts` 的 Rolldown 插件；如果缺少 `dist`，先在 `../../lui` 安装工作区依赖，再执行 `pnpm --filter lusx-ts run build`。其余 JS 依赖使用仓库的 `bun.lock`。Effect UI 另需已安装依赖的 `../../ui`；Lui 需要 Gleam ≥ 1.14。中文使用系统字体。

`run.sh` 会构建对应的 Gallery 入口。直接用 Cargo 时，以 Solid 为例，先运行 `bun ./build.mjs --gallery solid`，再运行 `IBEX_BLITZ_APP=build/gallery-solid.js cargo run --locked --features gallery --example gallery`。构建会校验 Blitz 0.3.0-beta.7 发布包的 SHA-256，在 `build/` 下依次应用[固定提交的上游补丁](../../native-patches/upstream/)和[本地差异](../../native-patches/local/)。有缓存时无需下载 Blitz，缺失时只从 crates.io 获取发布包，不跟踪 PR 分支或修改 Cargo 缓存。

[Effect UI](effect.ts)、[Solid](solid.ts)、[Lui](../../adapters/lui/src/gallery.gleam) 和 [React](react.js) 各自管理视图和编辑状态，共用 [Lusx 样式](appearance.ts)与 [UI SDK 原生适配器](../../adapters/ui-sdk.ts)。明暗色板在 [theme.ts](theme.ts)，海报、编辑器和各组示例使用 `*.styles.ts`。构建 Gallery 时自动生成 `build/gallery.lusx.css` 和对应的类名，动态尺寸与颜色也由 Lusx 生成，不直接编辑 CSS。

打开后直接进入**组件示例**。[UI SDK 组件清单](https://ui-sdk.dev/docs/solid/components)中的 55 项都可以操作。按英文名、连字符名称或中文用途搜索，选中结果就能试用；在列表中用上下键切换，`Home` / `End` 跳到首尾。`Escape` 先关闭当前弹层，再清空搜索，最后切换到海报编辑器。**重置示例**只重置当前组件，不影响搜索和海报。

界面沿用 z-shell `DESIGN.md` 的桌面设置布局、明暗 tonal 色板、焦点环和控件尺寸。默认深色，顶部可切换主题。窄窗口把侧栏移到示例上方。点**海报编辑器**可以组合试用控件，返回示例时保留海报。

- **基础控件**：用原生单选框选择波形、阶梯或山峰，用复选框切换圆角。步进器每次增减 4 条，范围 4–32。进度条和海报同步变化。展开「更多选项」可反转海报配色。
- **色彩列表**：按中文名称或十六进制色值过滤，试试 `朱砂`、`#b43d` 和无匹配项。过滤让原列表回到顶部，不取消选色。点「清空」会把焦点还给搜索框；在搜索框按 `Escape` 可清空非空查询，输入法组词期间不拦截。反转顺序会复用色块节点。
- **文字排版**：输入标题，切换字号、对齐方式和字重。换页保留编辑结果。主题不改变海报本身的配色；「全部重置」恢复初始海报和深色主题，回到编辑器第一页。

## UI SDK

海报编辑器共用 Button、Tabs、Switch、Collapsible、Progress、Toggle 和 Segmented Control。分类用左右键循环切换，`Home` / `End` 跳到首尾；字号和对齐方式也支持上下键。开关按空格松开时切换，「更多选项」可用回车展开或收起。文本输入、标签、单选框和复选框仍使用 Blitz 原生控件。

启用 `ui` 后，给根节点传 `ui:root` 和受控的 `ui:value`，后代用 `ui:slot` 绑定到最近的根。框架通过自己的 `click` 处理程序响应 SDK 接受的操作，随后把新值传回根节点。例如在 Solid 中：

```ts
import { h, start } from "../../adapters/solid.ts"
import { ui } from "../../adapters/ui-sdk.ts"
import { createSignal } from "solid-js"

start(() => {
  const [dark, setDark] = createSignal(false)
  return h("button", {
    "ui:root": "switch", "ui:value": () => String(dark()),
    click: () => { setDark((value) => !value) },
  }, "深色模式")
}, ui)
```

React 使用 `start(element, ui)`，Effect UI 使用 `start(mount, blitz, undefined, ui)`，Lui 使用 `ibex_blitz_ui.start(component, props)`。`ui:value` 在选项上表示选项的字符串值，在开关上为 `"true"` / `"false"`。`ui:disabled` 也使用这两个字符串；进度条用 `ui:max` 指定上限。SDK 生成角色和状态属性；需要自定义关联时给面板和按钮设置唯一的 `id`。

适配器直接使用锁定版本的 `@ui-sdk/core`。`@ui-sdk/core/renderer` 是上游内部接口，升级时要验证各端交互。示例页由[共用展示层](showcase.ts)按[清单](catalog.ts)一次挂载一个[示例](demos/)。示例使用 Core 的组件、控制器或数据模型，依赖浏览器 DOM 的行为通过 Blitz 事件和原生控件实现；55 个示例不等于 55 个通用 `ui:root` 绑定。

- File Input 在内置资源中选择、预览和移除文件，不读取系统文件。Image Cropper 可拖动、缩放和预览内置海报，不写出文件。
- Password Input 用可切换的视觉遮罩演示显隐，请勿输入真实密码。Toast 保留撤销入口，直到撤销或关闭。弹层显示在示例区内。

## 原生检查

```sh
for ui in effect solid lui react; do
  GALLERY_CAPTURE="build/gallery-$ui" ./run.sh --gallery "$ui" --smoke || exit 1
done
magick -size 1040x652 -depth 8 rgba:build/gallery-effect/controls-1040x652.rgba build/gallery-effect.png
```

`--smoke` 不打开窗口。它逐项运行 55 个示例的交互场景，检查滑块、裁剪框和分隔条的指针捕获及拖动结果，并检查编辑器键盘导航、受控选中态、边界禁用、预编辑和占位文字、列表与行的身份、滚动复位、输入焦点、搜索、空结果、跨页状态、重置和卸载。`GALLERY_CAPTURE` 可省略；指定目录才会用 Vello CPU 保存示例、编辑器和窄窗口的 RGBA 帧，尺寸见文件名。这个检查不覆盖窗口管理器、系统输入法候选框或 GPU 呈现。

## 制作时发现的不足与修复

| 原有问题 | 现在的用法与边界 |
| --- | --- |
| 中文分词缺少模型 | Gallery 自动启用 `complex-scripts`。其他应用可单独用 `cargo run --locked --features complex-scripts`，默认基准不加载该模型。 |
| Lui 布尔值大小写导致样式失效 | 用 `ibex_blitz.data_bool`、`aria_bool` 写小写 `true` / `false`。`disabled` 等 HTML 存在型属性仍用专用布尔构造器。 |
| 空输入框没有提示语 | 原生文本框用独立布局绘制 `::placeholder`，可用 `:placeholder-shown` 选中。提示不进入值或选区，预编辑时隐藏。保留可见标签。 |
| 过滤需重建滚动区，滚动数据不全 | `scroll` 提供 `top`、`left`、`scrollHeight`、`scrollWidth`、`clientHeight`、`clientWidth`。布局后执行 `scrollTo`（非负整数 CSS 像素）、`scrollIntoView` 或 `focus`。视图也可用 `blitz:scroll-reset`、`blitz:scroll-into-view`、`blitz:focus`，仅在非空值首次出现或改变时触发；空字符串也是有效请求。 |
| 控件只能写 HTML 属性 | 用 Effect 的 `h.input.value()` / `.checked()`、Solid 的 `value` / `checked` 或 Lui 的 `html.value` / `html.checked` 绑定当前值。文本听 `input`，单选和复选听 `change`。模型拒绝编辑时宿主恢复旧值；移除绑定时清空或取消选中并解除控制。 |
| 键盘、指针、焦点和默认动作不可控 | [事件表](../../host/events.ts)列出键盘、点击坐标、指针、捕获与焦点事件。`preventDefault: true` 表示处理后取消，`"always"` 表示无条件取消；Lui 对应 `PreventOnHandled`、`PreventAlways`。`pointerdown` 可请求 `capturePointer`。同步决策先于默认动作，节点变更等原生分发结束后再执行。 |
| 多端接口及样本容易漂移 | [Effect](../../adapters/effect.ts)、[Solid](../../adapters/solid.ts)、[Lui](../../adapters/lui/src/ibex_blitz.gleam) 和 [React](../../adapters/react.js) 共用宿主事件与受控属性。色板只编辑 [inks.json](inks.json)，打包时生成 TypeScript 和 Gleam 常量。 |

# Ibex Gallery

在仓库根目录选择一个前端。每条命令只打包所选入口，打开同一套原生组件示例，不需要 `gui-bench`、浏览器或本地服务器。

```sh
./run.sh --gallery effect
./run.sh --gallery solid
./run.sh --gallery lui
```

需要 Bun、Rust 和宿主引用的 `../../js-runtime/ibex`。Effect UI 需要已安装依赖的 `../../ui`；Solid 使用仓库的 `bun.lock`；Lui 需要 Gleam ≥ 1.14 和 `../../lui`。中文使用系统字体。

[Effect UI](effect.ts) 用消息和 `Component.define`，[Solid](solid.ts) 用信号和 `mapArray`，[Lui](../../adapters/lui/src/gallery.gleam) 用 Gleam 的 `Model`、`Msg` 与 `component.simple`。三端使用同一份 [样式](gallery.css)，由各自的视图和事件处理程序驱动海报，不是三张静态截图。

- **基础控件**：选择波形、阶梯或山峰；步进器每次增减 4 条，范围 4–32。进度条和海报同步变化。切换圆角，展开「更多选项」反转海报配色。
- **色彩列表**：按中文名称或十六进制色值过滤，试试 `朱砂`、`#b43d` 和无匹配项。可清空、反转顺序、滚动和选色。过滤重置列表滚动位置，不取消已经选中的颜色。
- **文字排版**：输入标题，切换字号、对齐方式和字重。换页保留编辑结果。深色模式只改变编辑器；「全部重置」恢复初始海报、主题、搜索和第一页。

## 原生检查

```sh
for ui in effect solid lui; do
  GALLERY_CAPTURE="build/gallery-$ui" ./run.sh --gallery "$ui" --smoke || exit 1
done
magick -size 1040x652 -depth 8 rgba:build/gallery-effect/controls-1040x652.rgba build/gallery-effect.png
```

`--smoke` 不打开窗口。它通过 Blitz 指针命中、IME 输入和滚动通知操作界面，检查边界禁用、重排时的节点身份、输入焦点、空结果、跨页状态、重置和卸载。`GALLERY_CAPTURE` 可省略；指定目录才会用 Vello CPU 保存三个页签和窄窗口的 RGBA 帧，尺寸见文件名。这个检查不覆盖窗口管理器、系统输入法候选框或 GPU 呈现。

## 制作时发现的不足

| 场景 | 限制和影响 | Gallery 的处理及可改进处 |
| --- | --- | --- |
| 中文分词 | 原宿主未启用 Parley 的 `complex-scripts`。显示中文时调试构建反复输出 `No segmentation model for complex script: Chinese/Japanese`，能画出字不代表词边界正确。 | 仅 Gallery 的 Cargo 特性启用 `parley/complex-scripts`，不改变原有基准的特性组合。 |
| 选中态和圆角在 Lui 消失 | Gleam 的 `bool.to_string` 生成 `True` / `False`。直接写入 `data-*` 和 `aria-*` 时，CSS 的小写属性值选择器未命中。 | 已改用小写值及 `html.aria_expanded`，原生检查覆盖开关初值和反转后的状态。 |
| 输入提示 | 色彩列表空输入框设置了 `placeholder`，但本版 Blitz 离屏帧没有显示提示语。 | 筛选方式写进始终可见的标签，不靠占位文字解释输入格式。 |
| 过滤后回到列表顶部 | [宿主事件](../../host/index.ts)能读到 `top` 和 `height`，但[协议](../../protocol.json)没有写入滚动位置的操作。Lui 的 `ScrollPayload` 其余几项由[桥接层](../../adapters/lui/src/ibex_blitz_ffi.mjs)填零，不能拿它们计算滚动进度。 | 查询变化时只重建滚动区，保留搜索框；反转顺序时复用带键的行。若需要保留行状态或定位某一行，宿主应提供滚动定位接口。 |
| 文本框、开关等受控组件 | [Effect 适配器](../../adapters/effect.ts)拒绝 `setProp`，Lui 的 `html.value`、`html.checked` 也会走不支持的 DOM property 路径。Solid 的 `h` 则把非事件属性按字符串写入。 | 文本框写 `value` 属性并监听 `input`；开关用可聚焦按钮和 `aria-checked`。没有把属性透传当作完整的浏览器受控表单支持。 |
| 键盘和指针交互 | [原生分发](../../src/scheduler.rs)只转交点击、输入和滚动，且在默认动作之后通知最内层监听器。前端拿不到点击坐标、按键或取消默认动作的机会。 | 分类使用普通按钮和 `aria-pressed`，不声称支持需要方向键导航的完整 ARIA Tab 模式；用步进器而非拖动滑块。要展示这些控件需先扩展事件与默认动作约定。 |
| 三端编写相同交互 | Effect 的 `h.el` 事件参数是 `unknown`；Solid 要区分静态子节点和动态插入区；Lui 要将 `EventPayload` 解构成消息。TS 和 Gleam 也不能直接共享同一个类型化的颜色常量。 | 两个 TS 入口共享[样本](samples.ts)，Gleam 保留原生声明。新增色板或修改交互需同步 Gleam，适合用同一组原生操作检查差异；若样本继续增长，可从同一份数据生成两端常量。 |

# Effect UI × Ibex × Blitz：P0–P4 配对结果

**默认仍用 P1。** 本轮把 P2、P3、P4a 和 P4b 做成可运行的对照，不把后续阶段的实现等同于准入。P2 减少了名称字节，但没有稳定降低尾延迟；P3 在这版 Ibex 上需要额外回收，反而更慢。Disclosure 默认走 P4a，只有显式指定 `--compact` 才用 P4b。

- [分阶段数据](candidates.csv)：20,424 个 turn，微基准汇总、每次页面观测、冷启动、分配与回收。
- [原生窗口](native.csv)：12 个 Wayland 进程，64 条原始观测。每项排序、搜索各两次，不估计 GUI p95。
- [动态变量](style.csv)：另开挂载，各 500 次变量更新，分别计更新、样式遍历。
- [历史 P0/P1](results.zh-CN.md)：保留旧数据，不跨版本混算。

## 复现

下表和 `native.csv` 是单线程 Vello CPU 的历史基线。当前原生窗口默认优先使用硬件 GPU，初始化失败、只找到软件适配器或设备丢失时切换到并行 Vello CPU，保留当前页面。实际后端和回退原因见标准错误；离屏配对仍用 CPU。只用并行 CPU 时给应用的 Cargo 命令加 `--no-default-features --features parallel-raster`；复现单线程 CPU 时只关闭默认特性，例如 `cargo run --release --locked --no-default-features --features gui-bench --example dashboard -- --scenario app --rows 300`。

在 `ibex-blitz-prototype/` 执行。需要已安装依赖的 `../../ui`、已构建 `lusx-ts` 的 `../../lui`、`../../js-runtime/ibex` 和带本地应用源码的 `../../gui-bench`。若缺少插件产物，在 `../../lui/packages/lusx-ts` 安装工作区依赖后运行 `pnpm run build`。先生成脚本与协议，再编译嵌入这些产物的宿主。计时不含打包和编译。

```sh
./run.sh --smoke
cargo test --locked --lib
export CARGO_PROFILE_RELEASE_DEBUG=1
bun ./build.mjs --profile
bun test bridge.test.mjs src/runtime/frame/writer.test.mjs styles/disclosure.test.mjs
../../ui/node_modules/.bin/tsc -p tsconfig.json
cargo test --release --locked --features gui-bench --lib --example dashboard --example disclosure -- --test-threads=1
./profile.sh                      # 单独执行上面标为 ignored 的配对实验
./profile/probes.sh               # Linux，gui-bench 的 Fakeland runner 与固定 ROI
./profile.sh memory --rows 300    # Linux，单独启动一个原生窗口，采样后退出
```

### 单独运行原生应用

```sh
./run.sh                              # 默认 Effect UI，入口 app.ts
./run.sh --frontend solid             # examples/solid.ts
./run.sh --frontend lui               # adapters/lui/src/counter.gleam
./run.sh --frontend react             # 可选对照
./run.sh --entry examples/solid.ts
./run.sh --entry adapters/lui/src/counter.gleam
```

上述计数器均可追加 `--smoke`，检查原生指针命中、节点复用和卸载。每个应用只打包自己的依赖，不需要 `gui-bench`。Solid 使用 `adapters/solid.ts` 的 `start` 和 `h`；Effect UI 使用 `adapters/effect.ts` 的 `start` 和 `blitz`。两者可用 `--entry` 指定自己的 JS/TS 入口。

Gleam 需要安装 Gleam 1.14 或更高版本，并保留 `../../lui`。在 Gleam 项目中将 `ibex_blitz_lui` 和 `lui` 分别设为指向本仓库 `adapters/lui` 和同一份 Lui 源码的路径依赖。入口放在项目 `src/` 下，`main` 中用 `ibex_blitz.start(component, props)` 挂载。`--entry` 直接接受 `.gleam` 文件，无需额外编写 JS。示例中的 `Model`、`Msg`、`update`、`view` 均为 Gleam 代码。

原生程序支持受控输入、键盘、指针、焦点与滚动事件，以及布局后的滚动和聚焦命令；不提供浏览器 DOM 或浏览器事件循环。协议已升级到 v2，请先重新打包再运行 Cargo。构建需要 `tar` 和 `patch`，用于在 `build/` 中准备固定版本的 Blitz 依赖。

用 `./run.sh --gallery effect`（或 `solid`、`lui`）打开交互式组件画廊。三端的操作、冒烟检查和原生适配限制见 [Gallery](../examples/gallery/README.zh-CN.md)。

### 前端对照

```sh
./profile.sh frontends                         # 另需 Gleam；离屏比较 Effect、Lui、Solid、React
./profile.sh frontends lui app --rows 300      # 原生窗口；可替换为 effect、solid、react
./profile.sh frontends solid list --rows 10000
```

四端共享 Ibex、Direct 指令、Blitz 和 CSS。Lui 使用 Gleam 编译的运行时，视图由 JS 调用其组件和 VDOM API；Solid 使用 universal 渲染器，React 使用 mutation reconciler。比较的是同步交互，非浏览器或异步任务性能。每个场景轮换顺序跑 8 次，每步核对有序 DOM、属性、文本和 CPU 绘制的 RGBA。原始值见 `build/frontends.jsonl`，中位数见 `build/frontends.csv`。`total_ms` 从事件分发计到离屏绘制结束，挂载的 `cold_plus_total_ms` 另含 VM、脚本、数据、文档与绘制器初始化，不含编译或窗口呈现。`heap_MiB` 是该步结束时 Ibex 计费堆，不是 RSS。

`build/turns.jsonl` 含逐轮纳秒数据，`build/comparison.csv` 对应本文的 `candidates.csv`。`build/variables.csv` 与 `build/style.csv` 是变量原始值与汇总。`build/*.rgba` 是 1280×800 的离屏帧；`build/native/` 保存窗口截图、每个步骤的 JSON、错误和有效性，`build/native.csv` 为原始响应与滚动计数。探针使用 `build/probes/` 中独立的 runner 包，复用原 runner 的依赖锁、启动、布局、输入和计时逻辑，不替换原应用。计数器和普通 `App::new` 不需要这些候选构建。

内置示例由 Cargo 在构建时预编译为 Ibex 字节码。切换行数或场景只传入 JSON 数据，不重新编译脚本。`App::new` 仍接收动态 JS；已有匹配版本的 `.ibc` 可用 `App::from_bytecode`。配对报告的 `script_B` 统计脚本源码与计时包装，不含独立传入的数据。

`build/memory.csv` 是当前进程在各阶段结束时的 `/proc/self/smaps_rollup` 快照（KiB），不是峰值或显存。PSS 按比例分摊共享页，私有内存为 `Private_Clean + Private_Dirty`；增量相对上一行，可能为负。探针先创建空窗口，`bytecode` 为准备模块字节，`ibex` 为初始化 VM 和 Web Core，`script` 包含加载模块和解析数据。随后创建 Blitz 文档与样式、挂载和布局。`mount` 同时包含 JS 组件、桥接和 DOM 写入。`gpu_init` 与 `cpu_init` 按实际后端区分；首帧单列，GPU 等待提交完成后采样。基线包含测试进程，内存复用与延迟分配都会影响增量，不能直接当成各组件的存活堆大小。

GPU 初始化按实例与驱动、窗口表面、适配器、设备、交换链、中间纹理、拷贝管线、Vello 拆分。`gpu_vello` 包含 Vello 计算着色器的编译；初始化总增量看 `gpu_init` 与 `layout` 的差值，不是 `gpu_init` 单行增量。只有主后端不可用时才尝试允许的次级后端，因此失败重试可能重复部分阶段。`WGPU_BACKEND` 可限制候选后端。`stage_us` 不含采样时间；`wgpu_allocated_bytes` / `wgpu_reserved_bytes` 是 wgpu 分配器报告的已分配与预留字节，后端不提供报告时留空。预留包含已分配，不等于驻留显存，也不要与进程 PSS 相加。

GPU 工作缓冲区按场景和视口分配，窗口复用已扩容的缓冲区。粗绘、精绘和窗口拷贝合并提交，呈现前检查 GPU 分配计数。容量不足时跳过精绘，扩容后重绘同一帧；超过设备限制则回退 CPU。比较 `first_frame` 时固定窗口尺寸和内容，并使用独立进程，避免前一大场景抬高后续读数。滚动是否受同步影响看同一刷新率下的 `missed_vblanks`。

手工运行：

```sh
./run.sh
BLITZ_CODEC=direct ./profile.sh app --rows 300   # json / direct / numeric / frame
BLITZ_CODEC=frame ./profile.sh list --rows 10000
cargo run --release --locked --features gui-bench --example disclosure
cargo run --release --locked --features gui-bench --example disclosure -- --compact
```

## P0 / P1：基准和准入

每项 5 组，每组每种编码 100 个稳定更新；同一逻辑负载，正反序交替。表中是各组桥接 p95 的中位数（µs）。CSV 的 `bridge_us` 为全部样本 p50，末两列是组 p95 的最小、最大值。目标为 p95 降低至少 15% 或分配量降低至少 25%，且收益超过基线波动；有可重复的 5% 以上小批次、首帧、输入或内存退化则不升级。

| 负载 | P0 预检 JSON | P1 直接值 | P2 数字元组 | P3 帧 |
|---|---:|---:|---:|---:|
| 空 | 2.520 | 1.220 | 1.100 | 10.991 |
| 文本 1 | 3.140 | 1.850 | 2.860 | 11.651 |
| 文本 100 | 32.711 | 17.170 | 16.061 | 43.742 |
| 混合文字 100 | 58.892 | 32.642 | 33.732 | 61.563 |
| 属性 100 | 36.962 | 15.930 | 16.431 | 46.942 |
| 移动 100 | 36.321 | 17.940 | 20.090 | 45.642 |
| 文本 1,000 | 287.110 | 138.715 | 138.265 | 292.060 |
| 混合文字 1,000 | 516.710 | 300.181 | 303.071 | 474.908 |
| 属性 1,000 | 310.921 | 140.745 | 143.486 | 320.952 |
| 移动 1,000 | 333.333 | 167.936 | 163.367 | 322.112 |

P1 对照带预检 P0，10 项 p95 下降 41.1%–56.9%，每项的组间范围均不重叠。千条属性每批中位分配从 4,021 次、262,218 B 降到 1 次、56,000 B。混合文字仍有 10,890 B 需要转码持有。P1 未消除 JS 元组分配；千条 ASCII 文本的 500 次更新触发 15 次 minor GC。

`raw_json_us` 是同轮截至 JSON 解析完毕、扣除 JS 业务时间的观测，不把未预检的结果写入 DOM；`bridge_us` 截至预检结束，同样扣除业务时间。`call_us` 含 JS 和编码，不重复相加。合成负载只发指令，写入过程计入编码；页面的指令写入与协调交错，`js_us` 含写入，`encode_us` 只计返回包装/序列化。真实页面看整轮和原生探针，不用扣除了写入时间的桥接列推断应用提速。`cold_us` 单列产物检查、VM、文档与渲染器初始化；`total_us` 从请求到离屏绘制完成，不含冷启动。

`strings` 是逻辑 UTF-8 字节，包括实际传输的操作名；`owned` 为需宿主持有的载荷，`wire` 仅计 JSON 文本。`allocs`、`allocated` 是请求至预检的进程分配器计数与字节，含 VM 和业务，不逐个统计 JS 对象。`peak_heap_B` 是轮末 Ibex charged bytes 的样本最大值，不是瞬时 RSS；`disposed_heap_B` 是卸载并强制 major GC 后、销毁 VM 前的读数。该次回收不计入业务 GC，池中已取回的内存也不算 VM 堆。300 行第 0 组的卸载读数依次为 888,010、887,730、888,458、823,770 B。

## P2：压缩名称，保留 P1

[单一清单](../protocol.json) 生成六种操作、参数约束和两个独立名称表。动态名称走字符串分支，文本和用户输入不入表。Rust 名称数组和名称字节估算 224 B，不含分配器与全局原子表开销。千条属性从 12,000 B 减到 3,000 B，但 p95 的组间范围从 140.035–146.476 µs 变为 140.655–145.785 µs。千条文本从 13,890 B 减到 6,890 B，p95 仅改善 0.3%。两种负载的中位分配仍是 56,000 B。没有扩大词表的依据。

## P3：有池命中，不采用

以 P2 为载体对照，以 P1 为准入基线。每个挂载一个池，最多 65,536 条指令、每条最多两个字符串、单串 1 MiB、批内字符串 8 MiB，含头最大 1,048,592 B 指令区。5,000 个稳定更新全部命中池，仍有 5,000 次 minor GC。单文本和千条属性均慢于 P1、P2。清零、写入、借用和回收成本不能用命中率抵消。

失败样本：300 行排序后输入 `z` 再清空，重建 4,800 个节点时见到写入中的视图长度变成 0。Ibex `268e3c8` 在分离后允许复用外部槽；同一槽在两次 minor GC 之间重复登记时，清扫可能再次处理已经清除标记的槽。宿主在上次分离的视图仍属新生代且其后没有 GC 时，先调用公开的 `collect_minor` 再获取 writer，耗时计入请求。没有修改 VM。此路径有独立回归测试；换 Ibex 版本后应重新验证，不把它当作普遍的池化成本。

发布前异常、超长和 fuel 耗尽均中止 writer。发布后保持 `PublishedFrame` 和字符串表 root 到预检、同步回放结束；坏帧同样释放，发布失败清理本轮 root 并废弃挂载。测试覆盖空帧、满帧、超一字、截断、索引、旧视图、最后一个读者、连续失败及发布中途分离。

## P4a / P4b：保留普通 Class

Rolldown 提取同一份 3,565 B 的作者 CSS，保留 UA 样式。Disclosure 的触发器、主题和焦点使用真实 Blitz 点击、计算样式、布局和像素验证。覆盖局部 padding、`unset`、宽度变量设置/移除/恢复、手写 Class 和展开/关闭。变量按属性差量更新，改变动态宽度只产生一条指令。

P4b 仅给重复行和控制按钮的最终静态组合分配构建内 ID；其余 Class 仍是字符串。挂载 Class 从 5,389 B 降至 1,127 B，清单的字符串和切片占 444 B，计时脚本缩小 392 B。Blitz 仍做 Class 解析和选择器匹配。四次挂载至首张离屏帧（不含冷启动）：P4a 6.061、4.856、5.208、4.621 ms；P4b 5.944、5.167、4.741、5.190 ms。

独立挂载，预热 10 次，再各测 5×100 次宽度变化。更新含同步回放，样式单测 `resolve_stylist(0)`，不叠加到常规布局计时。更新 p95（组 p95 中位数）366.733 → 363.653 µs，样式 11.120 → 10.260 µs，组间范围重叠。没有可靠的延迟收益，默认样例保留 P4a。

## 真实页面与未通过项

每种页面各跑四组离屏操作序列。按逻辑 ID 对照结构、顺序、文本、属性和样式；页面每轮比对 RGBA，微基准每组比对树。300 行第 0 组 P1 排序仅 296 条操作，桥接 0.151 ms，JS 22.221 ms，布局 4.656 ms，绘制 4.926 ms。10,000 行虚拟列表一次滚动实际 1,513 条操作，新建 527、移除 391、保留映射共 544 项，不能按一万行计算传输量。

原生另跑不带计时包装的同一宿主，144 Hz，1280×800，关闭基准窗口装饰以保持 GUI 探针坐标。三种场景各四种编码，均通过 runner 原有布局检查，同一场景的启动截图逐字节一致。`content_ms` 从启动到出现内容；响应按 gui-bench `response_samples`，取每次 `input_to_commit_ms` 加报告的 `commit_to_ready_p50` 中位数（本次为 0），不含等下一次刷新。300 行 P1 启动 369.905 ms，排序 33.945 / 31.967 ms，搜索/撤销 13.071 / 59.343 ms。虚拟列表没有搜索控件，只测排序和滚动。

**不能据此宣称 144 Hz 达标或排除 5% 回退。** 每格一次启动、一次滚动和每类输入两次响应，只作原始观测。300 行滑动四种编码分别错过 20、27、26、31 次刷新；虚拟列表均为 0。30 行不够长，按 runner 的行数约束改用滚轮而非连续滑动，四种编码均呈现 24 帧、错过 107 次刷新，不跨动作比较。

正确性门禁：默认库 20 项、对照库 46 项、dashboard 目标 14 项、Bun 7 项、TypeScript、计数器冒烟与单独的配对实验通过。不同目标含重复的共享用例。覆盖真实命中与跨 GC 身份、过期事件、非法末条、稀疏数组、空值、最大 ID、错误版本或摘要、未知 ID、任务未提交和失败关闭。

**回退**：关闭原挂载和 VM，选择上一版完整脚本、宿主、协议、词表、CSS 和清单，重新构建并新建挂载。禁止在失败的 turn 内切换编码、重试事件或混搭构建产物。

## 版本与指纹

- Linux `7.3.8-1-cachyos` x86-64，Ryzen 9 7950X，powersave，amdgpu `1002:744c`，系统字体，比例 1。Vello CPU，Fakeland 合成器 GLES。Bun 1.4.4、rustc 1.100.1、release + debug=1、单测试线程。runner 独立 release。
- 原型基点 `b7bc21b07168503ee536977395f7ab28e4a2d092` 加本次源码，下面命令的 SHA-256 为 `7e04929ecd91ad41353801d1e0fb2b117a3a93f21530e0a9788885da324867dd`。`Cargo.lock` 为 `f148c2150b68efe9b6794f1d6b2fb257dafde5204af8c11a54ffc7e381189a63`；Blitz `0.3.0-beta.7`、anyrender_vello_cpu `0.20.0`。
- Effect UI `9a74c8278e18ceea2ef0aa153d1b78fb69a8694a`，Ibex `268e3c896c5f43aaaef7de769fb6caf51cadbe67`，lui `5a99b6b77b034c23a26ea58026ea88138429a90f`，lusx-ts `0.1.0`，Rolldown `1.4.0`。插件 `dist/rolldown.js` SHA-256：`afea3fd34b3221a5b6a97665aea357ee5bbfebe2cdd53f88ae75a8423a8813be`。
- gui-bench `09e4a1f269d30d9da650fa128af787999839e935` 含本地应用文件，不能只按提交复现；[历史记录](results.zh-CN.md#条件)列出的应用源码组合摘要仍为 `cebdd45653261c548128b04750c64e8930d8ce2c12321823a8c63b4d41a3b288`。Fakeland `e374fc0ad1190f081cddf498bbe8fe96fdb94902`，runner 的 `Cargo.lock` SHA-256 为 `171355d8f298948d5a3a3b9d1d2a358d2ce5585f0740f84db987c030c978a827`。
- 协议 v1，`protocol.json` SHA-256 `4ecde341a42f0e1eaecb02eb733a66edf7ab325ed5b03558e5299c146fb27bce`。包含各候选产物摘要的 `build/artifacts.rs` 为 `612b11807179ee2e90ac095645a0cf5e1f0b0417c52ab3bf432f3551ac75a390`，`build/disclosure.css` 为 `679c7b5d9e1b2522be3105dc75a9db886039758e3b00453df0419e9777aede3b`。

```sh
(rg --files src examples profile styles | rg '\.(rs|js|ts|mjs|css|sh)$'; printf '%s\n' *.ts *.mjs *.sh Cargo.toml protocol.json tsconfig.json) | LC_ALL=C sort | xargs sha256sum | sha256sum
```

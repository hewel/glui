# Effect UI × Ibex × Blitz：P0 / P1 历史对照

当前实现、构建依赖、命令及原生窗口测量见 [P0–P4 对照](candidates.zh-CN.md)。以下数据和复现步骤对应原始 P0 / P1 版本，不与新版本的结果混算。

**采用 P1，停在这里。** 10 种微负载的桥接 p95 均下降超过 15%，且两侧的组间 p95 范围均不重叠。真实页面中，排序、挂载和滚动的大头已是 JS 协调、布局与绘制。没有证据支持再加操作码表、二进制缓冲区或样式清单。

[逐阶段数据](comparison.csv)保留每次 GUI 观测和微基准汇总。以下时间不代表屏幕呈现延迟。

## 使用与复现

在 `ibex-blitz-prototype/` 运行。需要同级工作区布局：`../../ui` 已安装 workspace 依赖，`../../js-runtime/ibex` 为本地 Rust 依赖；只有仪表盘和对照实验需要 `../../gui-bench`。打包先于编译，Rust 将对应的 JS 嵌入产物。

```sh
./run.sh                              # 默认计数器窗口
./run.sh --smoke                      # 指针命中、身份与卸载
bun test bridge.test.mjs
../../ui/node_modules/.bin/tsc -p tsconfig.json
cargo test --locked --lib

export CARGO_PROFILE_RELEASE_DEBUG=1
./profile.sh app --rows 300           # 交互式仪表盘
./profile.sh list --rows 10000        # 虚拟列表
./profile.sh                          # 无窗口，输出 build/turns.jsonl、comparison.csv、*.rgba
cargo test --release --locked --features gui-bench --example dashboard -- tests::committed_ime_text tests::pending_scroll
```

接自己的页面：按 [app.ts](../app.ts) 用 `start` 注册 `Renderer.mount` 和元素词表，按 [原生入口](../src/main.rs) 将打包结果交给 `App::new`。`run()` 管理窗口；`mount()` 用于嵌入。对宿主事件先用 `target(node)` 获取本次挂载的目标，再 `send`。点击是默认动作之后的通知，不提供同步 `preventDefault`。失败后废弃整个挂载，不重试事件；用匹配的 JS、CSS 和宿主重新启动。

## 条件

- 原型 `7ea3f573de`，带预检的 JSON `a99203abd9`，直接值 `755971b174`，原生仪表盘 `23b9c8f7e8`，对照程序 `a22d519ac5`。回退使用整套构建，不在运行中的 VM 切换协议。
- Linux x86-64，Ryzen 9 7950X，Bun 1.4.4，rustc 1.100.1，release + debug=1，单测试线程。Blitz `0.3.0-beta.7` 发布版、`anyrender_vello_cpu 0.20.0`，系统字体，1280×800，比例 1。`Cargo.lock` SHA-256 `fac6e7d2fca997b615572c30d7a7ba3dc87670dded5a65a34213503f7dd05121`。
- Effect UI `9a74c8278e18ceea2ef0aa153d1b78fb69a8694a`，Ibex `268e3c896c5f43aaaef7de769fb6caf51cadbe67`。gui-bench 基点 `09e4a1f269d30d9da650fa128af787999839e935` 含本地应用文件，**仅切换到该提交不足以复现**。`build/dashboard.js` SHA-256 `cb8513b68364832363a07657b5747d9b3f5dc5cd179bfa0e24f28171ec2a6b1b`。以下命令的组合摘要为 `cebdd45653261c548128b04750c64e8930d8ce2c12321823a8c63b4d41a3b288`：

```bash
sha256sum ../../gui-bench/apps/{effect-shared/{dashboard,data,orders}.ts,tauri/src/payload.rs,tauri/ui/src/order.ts,shared/{cli,dashboard}.rs,tauri/ui/src/dashboard/dashboard.css,effect-blitz/src/dashboard.css} | sha256sum
```

## 口径与结果

两个独立 VM 使用同一份页面、数据和定时外壳。JSON 对照在 JS 入口解析请求并序列化结果，Rust 读成 `Vec<Value>` 后走同一套类型检查、树预检和回放。`raw_json_us` 截至通用 JSON 树解析完成，不含后续校验，**不是**旧版窗口总耗时。`bridge_us` 是构造请求至预检结束减去 JS 业务时间；`call_us` 已包含 `js_us` 和 `encode_us`，不能重复相加。直接值的编码计时只剩计时器开销。`cold_us` 单列文档、脚本编译、VM 与渲染器初始化，不含打包，不计入 `total_us`。

微基准各预热 10 轮，再做 5 组、每组每路径 100 次更新，交替先后顺序。p50 为全部样本的中位数；p95 为各组最近秩 p95 的中位数，范围为组间极值。时间为 µs；不做布局绘制。

| 操作 | P0 p50 / p95 | P1 p50 / p95 | P0 p95 范围 | P1 p95 范围 |
|---|---:|---:|---:|---:|
| 空 | 1.16 / 1.24 | 0.60 / 0.64 | 1.22–1.27 | 0.63–0.65 |
| 单条文本 | 1.45 / 1.54 | 0.70 / 0.75 | 1.52–1.92 | 0.73–0.80 |
| 1,000 条 ASCII 文本 | 194.52 / 211.25 | 57.68 / 61.69 | 204.55–214.62 | 61.28–63.69 |
| 1,000 条混合文本 | 273.80 / 302.29 | 70.81 / 79.18 | 287.69–335.31 | 75.85–90.66 |
| 1,000 条属性 | 235.73 / 243.79 | 70.79 / 74.58 | 240.26–265.24 | 72.94–75.89 |
| 1,000 次移动 | 232.56 / 255.18 | 79.78 / 88.95 | 242.24–316.89 | 83.42–114.24 |

`strings` 含操作名的逻辑 UTF-8 字节；`owned` 是解码后持有的字符串载荷字节。`wire` 仅指结果 JSON 字节，直接值填 0 不表示没有数组或没有内存开销。千条 ASCII 文本的 P1 中位分配为 1 次、56,000 B；混合文本仍需持有 10,890 B，500 轮发生 20 次 minor GC。千次移动的 P1 DOM 回放中位数为 699 µs，显著大于桥接。

`allocs` / `allocated` 由测试进程的系统分配器统计请求开始至预检完成（包含 VM 和业务，次数含重分配），不是仅解码，也不逐个计数 JS 对象。`peak_heap_B` 为该行样本在轮末采到的最大 Ibex charged bytes，非进程 RSS 或瞬时峰值。`disposed_heap_B` 是卸载后强制大回收、销毁 VM 前的读数，该次回收不计入业务 GC。300 行页面在第 0 组卸载后为 P0 886,982 B、P1 886,702 B。

## GUI 边界与未通过项

两侧都接入 gui-bench 的真实 Effect 组件、数据、CSS 和 Vello CPU，按相反顺序各先跑两次。每轮比较逻辑树与离屏 RGBA。`app` 依次挂载、按金额排序、输入 `z`、清空、滚动 520 px、卸载；`list` 没有搜索框，挂载、排序、滚动 5,200 px、卸载。滚动万行列表实际产生 1,513 条操作，创建 527、删除 391 个节点，含根共 544 个映射。

- 第 0 组 300 行排序：P1 35.19 ms，其中 JS 24.48 ms，桥接 0.17 ms，布局与绘制共 10.38 ms。挂载的桥接从 5.20 降到 3.09 ms，但该次离屏总时间从 68.76 升到 74.70 ms；另三组 P1 均较低。30 行滚动也有单次超过 5% 的波动，且随运行顺序变化。不能据此宣称帧率或每个场景都加速。
- 这里只测从投递逻辑请求到 CPU 离屏结果，未测 Wayland runner 的输入到完成帧（含提交和 GPU），不报告 GUI p95。原生点击、IME 与滚动另走未插桩 `Document` 事件链验证，不混入计时。
- 正确性：20 个 Rust 核心测试、1 个 Bun 任务边界测试、2 个原生页面事件测试、计数器冒烟及 TypeScript 检查通过。对照运行 10,168 轮，计数器跨 GC 的操作和节点身份一致；大页面每轮、微基准每组结束时树一致。未发现需要升级协议的热点。

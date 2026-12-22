# Phase 2 离线重放与影子内核测量

[measure_projection](examples/measure_projection.rs) 复用标准源码宿主、生产投影和合并判定。
[measure.py](measure.py) 使用 [影子门禁](../../check_ownership_shadow.py) 的用户语料与报告解析器，
复用 [bench 调度](../../bench_run.py) 和 [wait4 采样](../../e2_two_source_shadow_pilot.py)。
旧的 `corpus_shape` 是 AST 估算，`../rust/examples/measure_*` 用合成图，三组结果各自计量。

## 从仓库根目录重跑

使用同一检出的 `kovenc`，记录实际构建 profile。下例 CLI 为 dev，离线样例为 release。
输出使用新目录，避免覆盖原始回执。所有 Cargo 命令串行执行。

```sh
export CARGO_INCREMENTAL=0
cargo build -p lang-cli --locked --offline -j 3
replay=scripts/loan_kernel/phase2_replay
target="$PWD/.local-artifacts/perf-target"
cargo test --manifest-path "$replay/Cargo.toml" --locked --offline --release -j 3 --target-dir "$target" --example measure_projection
python3 -m unittest discover -s "$replay" -p test_measure.py
cargo build --manifest-path "$replay/Cargo.toml" --locked --offline --release -j 3 --target-dir "$target" --example measure_projection
python3 "$replay/measure.py" --example "$target/release/examples/measure_projection" \
  --cli target/debug/kovenc --output .local-artifacts/perf-1045
```

`manifest.json` 保存 HEAD、宿主、二进制哈希、按顺序的源路径与哈希。`runs.jsonl` 保留预热、
失败与正式回执。离线 stdout 是 TSV，`file` 为本次实参的零基序号，函数按声明起点字节区分重载。
整批扫描的实参来自 manifest 的 `sources`，小样本来自 `cases`。只测一个文件可直接运行样例并传相对路径。

## 计量范围

- 每份 git 跟踪的用户 `.ko` 独立装配一次。检查单文件包路径，按语法、路径、名称、类型、
  常量和 ready 分组。文件读取在初始化计时之外，初始化含标准源码、名称检查、类型检查和最终类型准入。
  仅 ready 文件参与初始化分位数。离线宿主为取得包路径额外解析一次用户源，不执行 CLI 的 display 补全重试。
- `projection_ns` 包括全部用户顶层函数的 `project_function`，含范围外尝试。`analysis_ns` 仅含
  `tracked > 0` 的 `Projection::check`，包括校验和 lambda 合并，D01–D02 的实现还包括输入复制。内核拒绝按实计时；
  无效或不支持的内核输入导致失败。形状统计、格式化和打印在两段计时之外。空格位表示未测。
- `tracked` 是总槽数，含借用根、代理槽与各 lambda 体。仅 `Projection::single` 可读完整图时统计
  内核 CFG 的全部块、按不同后继计的边、`Root::Owned` 槽和静态 `BorrowOpen` 数。峰值是从入口
  沿 CFG 到达的最大同时持有数，由已校验的开闭序列求得。它包含隐藏持有，不含只在调用内生效的瞬时借用。
  这些量描述内核输入，不代表 SSA 或运行时对象数。
- 全语料串行扫描一次，按最近秩报告 P50/P90/P99/最大值。三个固定文件合批复测离线实现，再逐文件
  测同一 CLI 的 `kovenc check`。各预热一轮，再六轮，CLI 轮换文件次序并交替关开、开关。
  离线复测逐文件核对声明起点、判定、槽数和图规模。CLI 关闭时要求无输出，开启时要求全部函数一致且数量与离线相符，两侧必须成功退出。
- 进程时间包含启动到退出，峰值 RSS 是整个子进程的 `wait4` 高水位，单位 MiB。macOS 报告字节，
  Linux 报告 KiB 且可能包含 exec 前的 Python 内存，不能据此判定 Linux 小进程的内存变化。
  未控制系统缓存或主机负载。未测编译器构建、用户程序链接与执行，不用于认定成本预算或接管收益。

## D01–D02 基线

`c073a0695` 加本测量工具，macOS 26.6.2 arm64，Rust 1.96.0。817 文件中 679 ready，余下语法 42、
路径 19、名称 31、类型 37、常量 9。2,342 函数中 10 范围外、698 零槽、1,591 内核接受、43 内核拒绝。
49 个多图函数仅计槽与适用的时间。两次扫描逐文件、逐函数的身份、分类与规模相同。

| 量 | 样本数 | P50 / P90 / P99 / 最大 |
|---|---:|---|
| 总槽 | 2332 | 1 / 2 / 5 / 15 |
| CFG 块、边 | 2283 | 2 / 8 / 20 / 196，0 / 9 / 24 / 260 |
| 拥有槽 | 2283 | 0 / 2 / 4 / 12 |
| 借用开启点、同时持有峰值 | 2283 | 0 / 1 / 2 / 4，0 / 1 / 1 / 3 |
| 初始化 ms | 679 | 33.962 / 39.097 / 44.443 / 95.396 |
| 投影 µs | 2342 | 13.875 / 38.084 / 76.708 / 286.250 |
| 分析 µs | 1634 | 4.209 / 9.667 / 16.666 / 45.959 |

离线全量进程 26.119 s、31.938 MiB。三文件合批中位 95.433 ms、17.688 MiB，各阶段合计的中位数
依次为 88.454 ms、311.460 µs、73.104 µs。下表是 dev CLI 独立进程的最小值 / 中位数 / 最大值。

| 文件 | 关闭 ms | 开启 ms | 关闭 / 开启 RSS 中位 MiB |
|---|---|---|---|
| map_wordfreq | 652 / 721 / 950 | 687 / 708 / 1005 | 54.99 / 55.44 |
| query_pipeline | 700 / 731 / 1160 | 654 / 726 / 951 | 55.54 / 55.78 |
| external_loans | 686 / 716 / 858 | 655 / 688 / 924 | 55.04 / 55.33 |

三个文件的开关耗时区间均重叠，波动大于中位差，无法据此确定净增耗。release 阶段耗时与 dev CLI 不作差。

## D03 判定开销

D01 的 1,592 个有跟踪槽的单图中，889 个至多两块。该组最大图是 `map_wordfreq.batch`，
有 32 块、39 条边和 5 个拥有槽。196 块的最大图没有跟踪槽，影子不会为它运行判定。
[measure_verdict](examples/measure_verdict.rs) 选两批各 8 个小函数，分别覆盖接受和混合拒绝，
再单测上述 32 块图。固定源码和声明，先投影一次。每批预热 128 次，随后分别计时 8,192 次
复制并销毁输入、8,192 次完整判定并与预期比较。两段独立计时，不能相减估算判定耗时。

在 `902eb16ee` 只加相同的测量样例，和本批分别按下列命令构建并保留两份可执行文件。
用 [schedule](../../bench_run.py) 对两份程序预热一轮，再交替 AB、BA 各五轮。每次都核对
逐函数的名称、块数和完整判定，包括 5 个拒绝的代码、槽位与区间。每行 `batch` 依次为
文件名、函数数、复制总纳秒、判定总纳秒。各总数除以函数数与 8,192 得到每函数耗时。

```sh
CARGO_INCREMENTAL=0 cargo build --locked --offline --release -j 3 \
  --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml \
  --target-dir .local-artifacts/perf-target --example measure_verdict
.local-artifacts/perf-target/release/examples/measure_verdict
```

基线单独预热后重复三轮，每次复制的中位耗时为 331、334、2,795 ns，约为对应整次判定的
23%–25%。循环次序查询只读输入图，改为借用后外层和每个 lambda 各少一次整图复制，
查询状态仍逐次创建。本测量不含 lambda 多图、解析、投影、CLI 启动或用户程序执行。

在相同的 macOS arm64 宿主上做三批各十对测量，保留第一批高负载下的全部记录。17 个函数的
结果在全部轮次相同。下表的降幅取各对 `1 − 借用耗时 / 复制耗时` 的中位数。

| 输入 | 原判定中位 ns | 借用后中位 ns | 配对降幅中位 | 借用更快的轮数 |
|---|---:|---:|---:|---:|
| node，全部接受 | 2,611 | 1,833 | 28.28% | 22/30 |
| use-after-move，3 接受、5 拒绝 | 3,686 | 3,146 | 26.02% | 25/30 |
| map_wordfreq，batch | 39,198 | 31,579 | 28.37% | 23/30 |

三批分别统计时，各组的配对中位耗时都下降。宿主同时有其他构建，波动较大。例如 `batch`
原判定为 19–139 µs，借用后为 13–73 µs。保留只读借用，端到端影响仍未确定。

## D03 同构 Release 配对复测与热点结论

在 `d44eb19cd`（叠加 C03 测试、零运行时代码变更）上，使用同一 `--release` 构建配置编译
`kovenc`、`measure_projection` 与 `measure_verdict`，在 macOS arm64 宿主上执行全语料扫描、
三文件配对复测与 10 轮判定微基准：

- **全语料离线重放**（834 文件中 704 ready，2,403 函数：1,637 accept、55 reject、709 trivial、2 out_of_scope；总进程 `23.097 s`，峰值 RSS `32.875 MiB`）：
  - `init`（704 ready）：P50 `28.027 ms` / P90 `31.994 ms` / P99 `52.056 ms` / 最大 `63.122 ms`，合计 `20.336 s`。
  - `projection`（2,403 函数）：P50 `11.791 µs` / P90 `28.208 µs` / P99 `61.084 µs` / 最大 `265.959 µs`，合计 `35.251 ms`（占 `init` 的 `0.173%`）；最慢单函数为 `string_rehash.ko@115`（`266.0 µs`）。
  - `analysis`（1,692 有跟踪槽函数）：P50 `2.583 µs` / P90 `6.542 µs` / P99 `11.125 µs` / 最大 `54.125 µs`，合计 `5.564 ms`（占 `init` 的 `0.027%`）；最慢单函数为 `map_wordfreq/main.ko@85`（`batch`，32 块、39 边、5 拥有槽，`54.1 µs`）。
  - 三文件合批离线中位：`98.910 ms`、`17.758 MiB`，其中 `init` `93.241 ms`、`projection` `327.9 µs`、`analysis` `62.0 µs`（影子合计 `389.9 µs`，占 `init` 的 `0.42%`）。
- **同构 Release CLI 开关配对**（`kovenc check --release`，最小 / 中位 / 最大）：

| 文件 | 关闭 ms | 开启 ms | 关闭 / 开启 RSS 中位 MiB |
|---|---|---|---|
| map_wordfreq | 64.18 / 67.09 / 75.96 | 63.57 / 68.87 / 71.74 | 42.02 / 42.27 |
| query_pipeline | 65.51 / 70.22 / 75.37 | 65.90 / 68.25 / 75.61 | 42.20 / 42.46 |
| external_loans | 63.11 / 66.52 / 72.27 | 63.25 / 66.10 / 72.39 | 41.97 / 42.20 |

- **`measure_verdict` 10 轮每函数热态中位**（1 轮预热 + 10 轮，每批 8,192 次）：
  - `node.ko`（8 函数全接受）：复制 `135.4 ns/fn`，判定 `387.1 ns/fn`（区间 `361.8–449.4 ns`）。
  - `use-after-move.ko`（8 函数，3 接受 5 拒绝）：复制 `130.5 ns/fn`，判定 `442.9 ns/fn`（区间 `406.1–491.1 ns`）。
  - `map_wordfreq.ko`（`batch`，32 块 39 边）：复制 `1,174.0 ns/fn`，判定 `3,588.4 ns/fn`（区间 `3,355.6–5,020.8 ns`）。
- **热点结论**：同构 `--release` 下，全语料投影 + 分析总耗时仅占前端初始化的 `0.20%`（单文件约 `0.13 ms`），远小于 CLI 进程级抖动（±4 ms），RSS 净增稳定在 `+0.23–0.26 MiB`；当前无需为微基准引入高复杂度微优化，保持零行为风险的简洁内核实现即可。

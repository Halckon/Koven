# 运行 Koven 性能基准

从仓库根目录运行。需要 Python 3、当前仓库的 Rust/LLVM 工具链以及 Linux 或 macOS。默认语料来自 [conformance](../conformance/programs/)。要测运行负载，可重复传 `--program`，可选 `varint_loop`、`map_wordfreq` 和 `rc_graph`。各负载在固定批次内产生可校验结果；词频测四个热键，共享引用测固定扇出的构造、访问和释放。

真实程序暴露的[编译器缺口与最小回归](v1-repairs/README.md)单独复测。完整复写和跨语言性能对照在 Koven-Benchmarks 维护。

## 本地试采

下例适用于编译器源码与 Cargo 配置均对应 HEAD 的 checkout。Rust/LLVM 版本参数描述构建该二进制使用的工具链。第一次可选一个程序和两轮，核对输出与耗时。

```sh
cargo build --locked --release -p lang-cli --bin kovenc
python3 scripts/bench_run.py \
  --head target/release/kovenc --head-revision "$(git rev-parse HEAD)" \
  --profile release --rustc "$(rustc --version)" \
  --llvm "$("$LLVM_SYS_211_PREFIX/bin/llvm-config" --version)" \
  --program word_count --rounds 2 --warm-runs 1 \
  --output .local-artifacts/perf/raw.json
python3 scripts/bench_compare.py .local-artifacts/perf/raw.json
python3 scripts/bench_compare.py .local-artifacts/perf/raw.json --json
```

对照两个提交时，在各自的 checkout 和独立 Cargo target 中构建，再给同一次采样添加 `--base /path/to/other/kovenc --base-revision <完整提交号>`，使用偶数轮。两侧须使用相同的 profile、rustc 与 LLVM。校准 A/A 时，两侧传同一个二进制和同一个提交号。即使提交号不同，只要两侧二进制 SHA-256 相同，报告也会把差值标为校准数据。文件缓存不受控；每次发起编译的开销计入墙钟时间。采样器保存程序输入哈希、两侧编译器文件哈希、宿主信息与各次调用的状态。采样失败时返回非零，已生成的 raw 仍可用相同命令查看。

## 单独测量 check

排查短时检查成本时，在前面的本地命令中用 `--check-only` 替换 `--warm-runs 1`，并单独指定输出文件。例如已按上述方式构建 release 编译器时，可先做同版本校准。

```sh
python3 scripts/bench_run.py --check-only \
  --head target/release/kovenc --head-revision "$(git rev-parse HEAD)" \
  --base target/release/kovenc --base-revision "$(git rev-parse HEAD)" \
  --profile release --rustc "$(rustc --version)" \
  --llvm "$("$LLVM_SYS_211_PREFIX/bin/llvm-config" --version)" \
  --program word_count --rounds 10 --output .local-artifacts/perf/check-aa.json
python3 scripts/bench_compare.py .local-artifacts/perf/check-aa.json
```

此模式每轮只执行单文件 check，核验退出码与空标准流。原始记录和摘要分别为 `koven-bench-check-raw/1`、`koven-bench-check-summary/1`，协议为 `check-v1`。只列 check 墙时和 CPU 时间。它与完整采样的进程间隔不同，跨模式不比较绝对耗时。手动 CI 和托管证据转存仍使用完整流程。

当两个不同二进制的 check 墙时落在正式调查线内时，报告可附加 `paired_observation` 提示。要求每侧至少十轮、工具链已知、没有失败，墙时和 CPU 时间均不过噪声线。墙时中位差的绝对值须大于 base 中位数的 10% 和双方 MAD 之和，且每一轮的墙时差与 CPU 差都跟中位差同向。任一轮平局或反向就不提示。该提示供人工复查，不改变正式状态或退出码。A/A 只用于校准。

## 手动 CI 与读数

在 **Performance A/B** 中指定本仓两份完整提交 SHA，选一个宿主及 conformance 或 runtime 组。两侧共用发起工作流的 checkout 中的语料和预期结果。作业结束后看 summary，或下载 artifact。工作流申请保留 30 天，实际到期时间以 GitHub 返回的 expires_at 为准。正式归档时将原始证据移入约定的长期存储，并用显式 PR 登记摘要及来源。

原始格式为 `koven-bench-raw/1`，摘要为 `koven-bench-summary/1`。报告按程序列出每个指标的中位数、MAD、最小值、最大值和样本数。`--rounds` 是每侧每程序正式构建次数，`--warm-runs` 是每次构建在首启之后的热跑次数。预热轮从统计中排除。RSS 单位为 KiB，产物大小单位为字节，仅包含可执行文件本体；另行生成的调试文件不计入。任何一轮失败都会暂停该程序的方向判读。校准与双宿主验收条件见 [SPEC-0929](../docs/archive/specs/0929-program-performance-baseline.md)。

## 核查测量质量

- 手动作业在采样前先执行基准工具自测。Linux 需要 `/usr/bin/cc`，采样器在首次预热前构建一次[小型启动器](../scripts/bench_linux.c)。启动器在独立会话内 fork 并执行目标，记录从 fork 前到 wait4 返回的墙时、子进程 CPU 和峰值 RSS。超时覆盖整个会话。check 和 build 仍由 Python 直接启动。
- `config.runtime_measurement` 标识首启和热跑的方式。Linux 使用 `linux-fork-wait4`，macOS 使用 `direct-wait4`。旧回执缺少该字段，按直接启动读取。不同方式的启动开销不同，不能直接比较运行时间。旧 Linux 数据可能包含 Python 启动前的内存高水位，新测量仍受小型启动器和系统记账精度限制。旧 Linux 运行 RSS 或含零值的 Linux 热跑 RSS 标为 `rss_unreliable`，保留数值，暂停方向判断。
- 报告的 `noise_details` 按侧列出 MAD、极差或产物大小漂移的触发原因。时间指标还给出极值首次出现的正式轮次、热跑序号（均从 1 开始）和该次 CPU 时间。墙时尖峰与 CPU 时间的差异可辅助排查调度和等待，无法单独确定原因。报告仍保留所有有效样本。

## 首份托管基线

[Linux x86_64](baselines/linux-x86_64.json) 与 [macOS arm64](baselines/macos-arm64.json) 分别记录主干 `9c411ee18` 的手动试采。每个宿主分两组运行，各做一次 A/A 和一次 A/B。每侧每程序有 10 次正式构建，每次首启后热跑 2 次。两组的作业与机器身份分别记录在 `receipts` 中。

`koven-bench-host-baseline/1` 以同一二进制 A/A 的 head 侧为参考值。`aa_head` 各行依照 `aa_head_columns` 排列，包含样本数、中位数、MAD、最小值、最大值、head 侧噪声标志和两侧校准判读。`ab_status` 来自同作业的历史版本对照，`ab_changes` 仅列触发调查的变化。噪声超线的指标需重新采集才能判断方向。跨作业摘要仅供观察趋势。

本批 Linux 运行 RSS 在每个作业内均为常量，无法据此判断负载的内存差异。macOS 的全部 13 项程序均出现编译墙时噪声超线。具体分布见[托管验收](../docs/archive/specs/0929-program-performance-baseline.md#托管验收)。

## 到期前转存和离线核验

从成功的 Performance A/B 作业获取 run ID、attempt、宿主和工作流 checkout 的完整 SHA。该 SHA 标识采样脚本与语料，可能和测量的编译器版本不同。在语料与该作业一致的检出目录下，用已登录且能读取仓库 Actions 的 `gh` 执行。下例复用一次实际 Linux 作业的参数，到期后请换成新作业。

```sh
python3 scripts/bench_evidence.py capture \
  --run 49084993433 --attempt 1 --host linux \
  --harness 721eae7e140a1ff5da9c87fd032959d298012120 \
  --output .local-artifacts/perf/49084993433-1
```

命令只读访问 Halckon/Koven。通过核验后一次性发布 `evidence.zip` 和 `receipt.json`，目标目录必须尚不存在。核对输出中的 base、head、负载组和二进制对照方式，按[证据保留规则](../docs/development/testing.md#证据保留)将目录放入长期存储，并在独立的验收账本登记 ZIP 摘要与采样器 SHA。原始包不入 Git。

离线核对时从受审账本取得两个固定值。下面的示例读取上一步保存的 ZIP，不依赖 GitHub、网络或同目录的索引。

```sh
python3 scripts/bench_evidence.py verify .local-artifacts/perf/49084993433-1/evidence.zip \
  --sha256 b332c72be3651f6b1c8a9426ce36caf4f1eeefe4879b4661189368eef588e667 \
  --harness 721eae7e140a1ff5da9c87fd032959d298012120
```

两条命令均核对包身份、当前 checkout 的语料及预期字节、每次执行结果、轮次与两侧描述统计和差值。工具不执行包内代码。历史噪声判读与 Markdown 由原包摘要保护，不以新版报告器重新判定。若语料已变化，需要在保留相同输入的检出中复核。

## 测量用户项目测试

手动运行 [kovenc test 采样脚本](kovenc_test_bench.py)。首次可在仓库根目录用上面构建的编译器试采一例，再按需测量完整规模。

```sh
python3 -m unittest discover -s scripts/tests -p test_kovenc_test_bench.py
python3 bench/kovenc_test_bench.py --compiler target/release/kovenc --size 1
mkdir -p .local-artifacts/perf
python3 bench/kovenc_test_bench.py --compiler target/release/kovenc --rounds 3 \
  > .local-artifacts/perf/kovenc-test.json
```

默认依次生成 1、10、50、100 例的临时项目，每个规模跑一轮。可重复指定不同的 `--size`。每例断言同一个 internal 生产函数的返回值。每轮串行测量列举（`list`）、筛选（`filter`）和全量执行（`full`）。筛选使用完整限定名 `sample.testCase001`，固定三位编号使子串匹配只选中第一例。

加 `--workspace-member` 可测量带直接依赖的成员测试。脚本生成包含 `app` 和 `lib` 的工作区，通过 `test --workspace <project.toml> --member app` 运行。每例将 `lib` 导出的 `expected()` 与 `app` 内部的 `count()` 比较。报告增加 `"workspace_member": "app"`，输入摘要覆盖工作区和两个成员的清单及全部源码。事件位置仍相对于 `app`，额外的导入使首例位于 `tests/sample/cases.ko` 第 4 行第 5 列。

`koven-test-bench/1` 记录宿主系统、内核版本、架构、编译器及各输入文件的 SHA-256、参数和轮数。每个项目的 `wall_ns` 按轮次记录从发起命令到进程结束并收完输出的墙钟纳秒数，包含执行模式下的逐例编译、链接和运行。无预热，文件缓存不受控。计时后核验退出码、空 stderr、JSON Lines 事件顺序、声明位置、执行结果和末尾计数。任一失败即非零退出，整批不输出报告。大规模采样仅供手动观察，不设耗时门槛。

要区分前端检查、发射、链接和运行成本，使用开发特性 `test-timings` 构建，再显式加 `--timings`。例如在同一宿主用相同构建配置和输入各采三轮。

```sh
cargo build --locked --release -p lang-cli --bin kovenc --features test-timings
python3 bench/kovenc_test_bench.py --compiler target/release/kovenc --timings \
  --size 1 --size 10 --rounds 3
python3 bench/kovenc_test_bench.py --compiler target/release/kovenc --timings \
  --workspace-member --size 1 --size 10 --rounds 3
```

此模式为编译器进程设置 `KOVENC_TEST_TIMINGS=1`，要求 stderr 恰有一行 `koven.test-timings/1` JSON。报告增加与 `wall_ns` 轮次和模式一一对应的 `stages`，例如 `projects[0].stages[0].full.recheck` 包含该次调用的次数 `count` 和累计纳秒 `ns`。准备（`prepare`）和发现（`discover`）各一次，入口复核（`entry`）、发射（`emit`）、链接（`link`）和运行（`run`）各按实际执行例数计，列举时均为零。基础复查（`recheck`）允许每例一次或复用后为零。零次阶段耗时必须为零，所有阶段耗时之和不得超过该次墙钟耗时。报告、临时目录管理等开销仅计入墙钟。

## 大型主体固定点重放

从仓库根目录运行以下命令。小规模回归默认随前端库测试执行，大负载只在显式指定时运行。

```sh
cargo test --release -p lang-frontend --lib large_body_replay -- --ignored --nocapture
```

[负载生成器](../crates/lang-frontend/src/type_checking/compilation_unit/bodies/checker/replay_cost.rs)构造 512 个带隐式参数的转换函数、6 层 inout 写回链和一个先迭代再调用的循环。对照使用已知布尔值，重放组只在名称环境注册外部函数，令写回类型待定。这是前端恢复路径的合成程序，不依赖生产 CLI 接受未完成的程序。

输出的 `passes` 统计全单元主体检查轮数。对照为 1，重放组为 8，最后一轮还要消费循环回边。测试核对写回集合、循环位置、最终迭代源和转换函数的类型事实。`body_ns` 包括主体检查器构造和重放，不含解析、名称解析、签名收集和后续准入。比较相同输入的两个版本时各预热一次，交替先后顺序，取多轮中位数。此数值与上面的 CLI check 计时分开报告。

# 运行 Koven 性能基准

从仓库根目录运行。需要 Python 3、当前仓库的 Rust/LLVM 工具链以及 Linux 或 macOS。默认语料来自 [conformance](../conformance/programs/)。要测运行负载，可重复传 `--program`，可选 `varint_loop`、`map_wordfreq` 和 `rc_graph`。各负载在固定批次内产生可校验结果；词频测四个热键，共享引用测固定扇出的构造、访问和释放。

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

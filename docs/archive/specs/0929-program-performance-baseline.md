# SPEC-0929：用户程序性能基线首片

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：运行基准、核对报告或验收双宿主手动采样时 · **唯一真源**：本片的实现范围和验收记录

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | 6（开发工具，黑盒观测 check/build/native 入口） |
| 基点 | 主干 `2e2f02196b294d6320e14efc1285523d7315e70d` |
| 路线图 | [V7](../../roadmap/by-stage.md#p5-验收与发布) |
| 范围依据 | 用户要求审阅、修复并分阶段实施 [M5a 修订案](../../proposals/performance-baseline.md) |
| 语言语义变更 | 无 |

## 交付合同

在 Linux 或 macOS 上，固定一个 checkout 的语料和 oracle，测一个编译器或同机对照两个编译器。每侧先预热，再按轮串行 check、build、首启与热跑。对照轮使用 AB、BA 顺序交替，每侧轮数相等。每次构建使用新产物路径，每次执行校验输出；保留失败，报告注明样本数、单位和判读限制。十个验收程序使用现有 conformance 目录；运行成本负载位于 `bench/workloads/`。

手动工作流以受限权限获取两份固定提交，在一个作业内分别构建 release 编译器。调查结果供人工审阅。缺失或无效证据应当可见。阶段内计时、正式分发、nightly、PR 标签及性能预算的启用条件见修订案。

## 验收

1. 采样器自测覆盖输入身份、正确与错误输出、失败保留、轮次顺序、首启与热跑归属。
2. 报告器自测覆盖单位、样本量、失败与噪声、单侧描述和同机双向对照。
3. 使用本机真实 release 编译器运行十个程序及三个负载，核对期望输出，留存可复查的本地采样。
4. 固定 Linux 与 macOS 上各执行手动采集并检查 artifact。该项以实际 CI 作业为准。

## 验证记录

- 原稿基点和本页基点的编译器均由本机 Rust 1.96.0 与 LLVM 21.1.8 以 `cargo build --offline --locked --release -p lang-cli --bin kovenc` 构建，使用独立 target。head 为本页基点，base 为原稿的 `1ad8756c5afb384e32623383839c564362898a2c`。
- macOS arm64 上对十个验收程序执行 `--rounds 1 --warm-runs 1` 单侧试采。十个预热和十个正式循环全部成功，共三十次执行逐字节符合 oracle。正式轮新产物首启 8.08–11.79 秒、热跑 2.42–5.72 毫秒。宿主另有并发任务，启动时一分钟 load average 为 25.91；这批试采用于确认路径与数量，不适于判断性能方向。本机是 Apple M4、32 GiB（另行用 sysctl 核对；采样沙箱未读到这两项）。
- `python3 -m unittest discover -s scripts/tests -p 'test_bench*.py'` 在 macOS 和本机运行的固定 digest Linux/amd64 CI 镜像各通过 22 项。Linux 由 arm64 Docker 宿主运行，临时目录须允许执行文件；第一次的 noexec tmpfs 阻止了测试产物执行，改用可执行 tmpfs 后通过。
- 独立审阅发现 CI 双侧共享 Cargo target 会把 base 的缓存误用为 head、macOS 系统 Bash 在 nounset 下展开空数组会中断、身份缺失的原始 JSON 可产生方向结论。两侧现在各用独立 target，命令数组始终非空，报告器对缺失身份和不一致的已知构建设置拒绝生成报告。macOS 系统 Bash 3.2 已验证四种宿主与负载组选项组合的采样参数，工作流十个 shell 步骤通过语法检查。另对 varint 去掉延续位的变异执行真实原生负例，输入 128 产生预期的 `roundtrip failed`。
- 初版直接使用百万级单循环的负载在本机以 SIGSEGV 退出，Rc 负载的崩溃地址落在栈保护页。现将固定工作量分到有界函数批次；工作量、各键频数、往返校验和最终释放次数由各自的 oracle 检验。
- 对三个运行负载使用上述两份提交各做两轮、一轮一次热跑。18 个构建循环、30 次程序执行全部通过。两个独立构建的编译器 SHA-256 都是 `a28bc1391560cee498ef2b70fe14f8da329a4a52d8f733771d122870e2d99b9c`。报告将这次配对标为同一二进制的校准。四次热跑的实际范围为 varint 1.29–1.89 秒、词频 0.79–1.13 秒、共享引用 0.34–0.76 秒。相同提交与二进制的 word_count A/A 也通过全部六个构建循环。
- 补选含生产变动的历史基点 `40ee4aa834b8527c50e6393e8adb695352db816d`，以同一工具链和独立 target 构建。二进制 SHA-256 为 `270cdb300b45e911f783a5eccad362c12f7daf9e8b6d39a60c239f482ae21720`。与本页基点对 word_count 做两轮交错 A/B，六个构建循环、十次执行全部成功。报告确认两侧二进制不同，正式轮数低于调查下限。

## 托管验收

[实现 PR #819](https://github.com/Halckon/Koven/pull/819) 经[双宿主门禁](https://github.com/Halckon/Koven/actions/runs/48956974183)合入 [主干 9c411ee18](https://github.com/Halckon/Koven/actions/runs/48968340802)。该提交是所有采集的 head。A/A 两侧共用同一构建，A/B 的 base 固定为上文的 40ee4aa83。工作流与语料固定在 2bdd424200a83655f3357b5d07aeef6fd3edc970，与合入版本的采样代码和输入一致。

每侧每程序预热一次、正式构建十次，每次正式构建后执行一次首启和两次热跑。八个作业共 1144 个构建循环，3224 次程序执行，含 check 和 build 共 5512 次命令调用。逐个核对成功状态、压缩包摘要、工具链、输入哈希、返回码与输出，并从原始记录复算 Markdown 及 JSON。按每程序八个指标计数，超噪声线的项暂停判读。

| 宿主 | 组 | 对照 | 作业 | 线内 | 仅描述 | 噪声超线 | 触发调查 |
|---|---|---|---|---:|---:|---:|---:|
| linux-x86_64 | conformance | A/A | [48968371707](https://github.com/Halckon/Koven/actions/runs/48968371707/job/150613280553) | 57 | 22 | 1 | 0 |
| linux-x86_64 | conformance | A/B | [48968777200](https://github.com/Halckon/Koven/actions/runs/48968777200/job/150614577715) | 52 | 20 | 8 | 0 |
| linux-x86_64 | runtime | A/A | [48969414900](https://github.com/Halckon/Koven/actions/runs/48969414900/job/150616561178) | 17 | 5 | 2 | 0 |
| linux-x86_64 | runtime | A/B | [48970189103](https://github.com/Halckon/Koven/actions/runs/48970189103/job/150619007678) | 18 | 6 | 0 | 0 |
| macos-arm64 | conformance | A/A | [48968374110](https://github.com/Halckon/Koven/actions/runs/48968374110/job/150613286337) | 36 | 10 | 34 | 0 |
| macos-arm64 | conformance | A/B | [48969615444](https://github.com/Halckon/Koven/actions/runs/48969615444/job/150617196361) | 32 | 7 | 41 | 0 |
| macos-arm64 | runtime | A/A | [48981377058](https://github.com/Halckon/Koven/actions/runs/48981377058/job/150654821410) | 9 | 0 | 15 | 0 |
| macos-arm64 | runtime | A/B | [48986313461](https://github.com/Halckon/Koven/actions/runs/48986313461/job/150670496484) | 9 | 0 | 15 | 0 |

两宿主各有 104 个 A/B 指标。Linux 的 8 个超噪声指标为 6 项 build 墙时和 2 项 build CPU。macOS 有 56 项超噪声，覆盖全部 13 个程序的 check 墙时、build 墙时和 build CPU，因此此次不能判断 macOS 编译耗时的变化方向。Linux 的运行负载 A/A 和 A/B 分配到不同型号 CPU，每个作业内两侧共享同一机器，跨作业只保留趋势参考。

Linux 四个作业内，所有子程序首启与热跑的 wait4 峰值 RSS 各自恒定，按表中顺序为 33492、33212、32984、32872 KiB。保留原始判读，但这组读数无法区分负载的实际占用，不能据此确认运行内存稳定。

[Linux 摘要](../../../bench/baselines/linux-x86_64.json)和 [macOS 摘要](../../../bench/baselines/macos-arm64.json)保留作业与 artifact 身份、实际到期时间和逐指标统计。原始证据按作业在维护者主检出目录的 `.local-artifacts/perf-evidence/SPEC-0929/` 本地留存。运行方法与列定义见[基准说明](../../../bench/README.md)。本次验收限于手动采样和报告，调查线仍处于校准期。

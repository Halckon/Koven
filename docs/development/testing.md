# 测试与分层验收

> **性质**：工程规则 · **状态**：current · **读取时机**：选择、运行或报告验证时 · **唯一真源**：本页

验收以受影响契约为单位。每个 Spec 只维护一张“验收项 → 测试目标/过滤器 → 实际结果”表；
实施步骤引用该表，不再重复执行同一门禁。语言行为覆盖正反例、诊断码/Span；native 行为必须实际运行。

## 选择最小充分检查

| 变化 | 必需证据 | 按影响追加 |
|---|---|---|
| 纯文档、候选 guide、Spec 状态 | `python3 scripts/check_docs.py`、`git diff --check` | 检查器变更才运行其测试 |
| 单阶段内部实现 | fmt、受影响 crate clippy、直接行为测试 | 修改共享 helper 时追加调用方测试 |
| 公开类型或阶段产物 | 上一行及直接消费者契约测试 | 跨 crate API 追加 workspace check |
| SSA/LLVM/runtime | 定向 model/verifier/lowering 测试 | 相关 native 正反例；CLI 编排变化才追加 CLI build/run |
| workspace/依赖或无法界定的影响面 | 先列出受影响目标并扩大检查 | 说明仍未覆盖的范围与扩大理由 |

命令形态（占位符必须替换为仓库中存在的目标）：

```bash
cargo fmt --all -- --check
cargo clippy -p <affected-crate> --all-targets -- -D warnings
cargo test -p <affected-crate> --test <suite> <filter>
cargo test -p <affected-crate> --lib <module-or-test-filter>
```

跨 crate 检查使用 `cargo check --workspace --all-targets`。不固定要求每个切片运行整个 `--lib`、
workspace check 或 CLI build；每项追加检查必须对应实际影响。

## Linux CI 宿主分阶段迁移

核心 workspace check/clippy 与 targeted tests 的 Linux 矩阵固定 `ubuntu-26.04` x86_64，
辅助 job 同样固定该标签；macOS 保持 `macos-15`。LLVM 保持21.1.8，26.04使用Ubuntu
Resolute精确版本和SHA256包校验，不混用Noble包源、不降级系统liblzma。
这是待官方CI实际验收的宿主配置，不表示当前语言实现或已有失败已修复。

Preview 的 producer/独立consumer仍固定 `ubuntu-24.04`，保留原安装器和已测ABI闭包；
不是全量Ubuntu26迁移，也不宣称26构建产物兼容24。CI复用分别要求核心26与Preview24
的实跑job，不接受旧24核心证据顶替26。迁移需核真实runner镜像、包身份、LLDB Python
API及sanitizer，记录既有主线失败；不得删除旧合同或改变E3来取得迁移绿灯。
回滚应整体撤销宿主、安装器分派及job-name契约改动，不能只回退显示名称。

## 预置工具链与核心 job

[SPEC-0390](../archive/specs/0390-prebuilt-ci-toolchain.md)先独立构建并验收 Ubuntu26/Rust1.96/LLVM21.1.8
工具链镜像。已完成可信 main 发布，Linux Clippy/Targeted Tests 固定到
`ghcr.io/halckon/koven-ci-toolchain@sha256:b5ce8a4479579ecc57194e385f13109a52022114f0e19cab93fc426bdbb9500e`；
[发布验收](https://github.com/Halckon/Koven/actions/runs/42153917943/job/127696200046)已通过，
PR #322 的[核心 CI](https://github.com/Halckon/Koven/actions/runs/42161657885)已完成首轮真实 job-container 验收。
PR 镜像 workflow 不持有发布凭据，沿用完整 Linux 门禁；main 手动发布必须核同源码的
双平台与 Preview CI，发布同一次已验证 image ID，不重新构建另一份字节。
镜像不含仓库、Cargo 缓存或凭据，官方基础镜像及 Rust payload 固定 digest/SHA，LLVM
沿用原严格安装器。构建输入固定不等于整个 APT 闭包可逐字节重建，消费身份是最终镜像 digest。
Linux LLDB 测试显式保留 ASLR，避免为固定地址请求 personality 变更；完整源码/行号/函数
断点断言与 macOS 参数不变。默认容器安全设置保持，LLDB/native/sanitizer 失败不得跳过；
仅 Linux Clippy/Targeted Tests 使用镜像，显式 bash 与 UID/GID 1001；checkout 前
检查挂载与环境文件可写，明确 CARGO_HOME，保留原权限错误测试。Linux cache key 追加
完整 digest/verifier hash，既有 profile/prefix 与 macOS key 不变。容器中只离线核严格
版本/包身份，不以 apt/rustup 修复。Actions HOME、checkout、冷缓存查找/保存与产物上传
已在上述 CI 实际通过；缓存命中后的恢复/解包仍待验证，SPEC-0390 保持 in-progress。
Preview24 继续独立生产和消费，不能复用核心镜像证明发布 ABI。
独立镜像验收的 PR 路径限于 Docker 构建目录、实际安装和校验脚本、候选门禁入口及
`rust-toolchain.toml`。核心 CI 编排变更仍由固定镜像上的实际核心门禁验证。只调整
镜像 workflow 编排时，可在该分支手动执行镜像验收；发布仍只允许可信 main 手动执行。
普通文档追加仍通过 docs 门禁，候选镜像任务只在 PR 累计差异包含上述输入时触发。

## Linux CI 磁盘故障诊断

Linux targeted tests 在 checkout 后、缓存恢复后和 bounded composition 结束后记录只读
磁盘聚合；执行 composition 时至多采样 360 轮，每轮后等待 60 秒，`du` 每五轮一次。
每个 `df`/`du` 子命令最多运行 15 秒，输出直接进入 job 日志，不创建额外本地证据文件。
容量与 inode 分别记录，`du -sx` 仅测 workspace、target、runner temp、Cargo home、
`/tmp` 与 runner cached 目录；聚合可能重叠，不能相加当作总占用。采样不删除文件、
不执行 sudo，不改变测试命令、编译 profile、缓存或门禁；测量失败不代替测试退出码。

[PR #303 的 Ubuntu job](https://github.com/Halckon/Koven/actions/runs/41747282342/job/126305497097)
曾在 runner 写诊断日志时报告 ENOSPC，但这不是日志占满空间的证据。本候选只补充
可归因数据，尚未修复或验证该容量问题；严重耗尽仍可能使末次采样/日志上传不可用。
先对比容量、inode 和各类聚合的增长，再决定产物生命周期或 runner 容量策略；不要盲删
系统目录、cache 或日志，也不以减少测试/调低 debug 信息绕过既有 DWARF 与 native 合同。

## Linux CI 测试编译调试信息

Linux targeted tests 的 CI job 设置 `CARGO_PROFILE_DEV_DEBUG=1` 与
`CARGO_PROFILE_TEST_DEBUG=1`；macOS 保持 `2`。Cargo 的 `1` 是 limited，并非
`line-tables-only`：Rust 变量与类型调试信息减少，但不改变 Koven 生成的 DWARF。
本地开发配置、release/preview、Clippy、全部测试命令与汇总门禁保持不变。
Linux 测试使用稳定 `v1-test-debug1` cache prefix，避免恢复旧 debug=2 产物；
保留 rust-cache 的增量禁用与缓存保存行为。不共用不同 job 的 target，不删除测试。

[对照 PR #305](https://github.com/Halckon/Koven/pull/305) 的精确头
`26a976e4afd474614cdc7e2f737099006b96ef14` 在
[run 41760807462](https://github.com/Halckon/Koven/actions/runs/41760807462) 全部通过。
同次运行的两个冷缓存 Linux 臂均使用 ubuntu-26.04 镜像 20261025.179.1、Rust 1.96.0、
LLVM 21.1.8，初始盘容量 145GiB、空闲 88GiB；composition 末 target 从 debug=2 的
20,759,192KiB 降至 debug=1 的 12,034,036KiB，约减少 42.0%（8.32GiB）。
采样最低空闲从 67GiB 变为 76GiB，不是整个 job 的精确峰值；不保证固定节省比例，
也不据此宣称 #303 的 ENOSPC 已复现或根因完全解决。

正式候选恢复原两宿主矩阵，不保留额外对照臂。它继承 #304 的只读采样与 stub 环境
隔离修复；本次正式配置仍须精确头全套 CI，不能把 #305 实验绿灯当成新头验收。

## 证据保留

验收要求可追溯，不等于把全部运行产物提交 Git。Spec 中保留一份简要账本：
目标、精确输入提交、命令或测试选择、实际结果、未运行项/失败/平台限制，以及 CI run/job
或稳定来源链接。不要重复复制完整 job/artifact JSON、日志、全仓 source hash 表或教程源码。

- 持续测试真正读取的 fixture/golden 是版本化输入，放在所属 crate/tool 的测试目录；
  JSON 格式本身不是删除理由。最小独立复现源码可保留，避免依赖文档产物目录编译。
- 临时运行输出使用仓库外目录或 Git 忽略的 `.local-artifacts/`，不写入文档目录。
- 原始 stdout/stderr、完整 JSON 投影、下载包和测量 raw 留在 CI artifact 或已明确的
  长期存储；需要长期复核时记录保存位置、输入身份、摘要与保留期限，不能只留临时路径。
- `docs/development/evidence/` 仅保留每族短 `README.md` 历史索引（每页至多 120 行、16 KiB）；
  不以另建压缩包、扩展名或完整 Markdown dump 绕过。索引导航见[历史证据](evidence/README.md)。
  `.gitignore` 忽略该树的产物并放行目录/README；docs checker 继续拒绝强制加入的 dump。
  忽略规则不影响已跟踪文件，也不全局忽略 JSON 或测试 fixture。
- CI artifact 可能过期。旧材料退出当前树时逐组核对消费者，并将原链接机械改为既有
  固定提交的同路径；原字节仍在历史，失败、噪声及验收边界不得改写或伪称重跑。
  这会缩小 checkout 和未来 diff，不会缩小既有 Git 历史；历史重写需单独授权。
- 持久保留规则不放宽 CI 有效输入或复用判定；不要靠豁免 JSON/fixture 路径换取跳过测试。

## Codegen 大体积测试诊断

核心 codegen 测试继续启用 `loan-observation-test-support`。parent/child receipt 故障、
sanitizer 导出和生成资源导出共用 `scripts/run_codegen_default_tests.sh`，保留默认 feature、
原有测试选择和 Rust 源码行号。该入口仅为 `lang-codegen` 的测试编译配置行号表与
64 个编译单元。Koven 生成的 IR、DWARF、native 输出与 sanitizer 验收继续逐项比较。

普通 SSA 测试族及 LLVM/native 的大 payload 断言通过 `test_support::diagnostics` 把完整
证据写入系统临时目录的 `koven-codegen-diagnostics-<pid>-<sequence>.log`。每个测试线程
一份文件，首行标记测试名；create_new 防止旧文件和并行线程互相覆盖，缓冲写入后逐条 flush。
libtest 只捕获一次文件路径，失败聚合断言另输出最多240字符的单行预览。全文相等断言仍
逐字节比较，失败保存左右全文，并给出首个不同字节位置和有限上下文；保留 Unicode、EOF、
尾换行与 CRLF 的区别。泛型相等断言保持普通 assert_eq 的 eq 语义和消息懒求值。

成功/失败文件都保留，手动复核后可删除；临时目录没有长期保存保证，CI 长期证据仍需归档。
当前不新增上传机制。专用 PR120 stdout 导出协议、native/sanitizer 产物路径和简短状态输出
保持；不是全局 panic/unwrap 截断。运行全量时仍应将 stdout/stderr 重定向到文件，避免终端
重放未迁移或专用导出信息；不要把完整日志再用 tee 回传给 agent。
实际范围与验证见 [SPEC-0391](../archive/specs/0391-codegen-test-diagnostics.md)。

## 规范示例的分阶段门禁

`bash scripts/check_guide_litmus.sh` 执行文档结构检查及 Guide Litmus、两个相关 ownership
套件。Litmus 源码直接来自 Guide，known-gap 固定阶段、诊断码和范围，不能用 ignore/skip
或修改规范要求来取得通过；缺口行为变化时要核验实现，再同步
[覆盖账本](../architecture/guide-conformance.md)。此门禁还执行 SPEC-0241 的 Litmus4
单文件 native 与 enum-tag/SSA 定向回归，以及 SPEC-0240 的 Litmus12 两条 native 入口。
因此需要受支持的 LLVM/Clang；仍不等同于其他 native、全部语言功能或 frontend 全量验收。
两个 CI 宿主复用同一脚本，不另维护源码副本。

`check_stage_integration.sh` 还完整选择普通unit的 `owned_compilation_unit_view` 与
`owned_unit_view_compile_contracts` 两个integration targets；selection policy要求各出现一次。
它们分别验证工厂身份/只读事实与外部构造、能力、生命周期边界。
同一脚本也完整选择 `unit_name_snapshot` 与 `unit_name_snapshot_compile_contracts`，selection
policy要求各恰一次且不带过滤器：前者与旧手工名称前缀比较完整facts/诊断及canonical来源，
后者以外部rustc正反例验证owner封闭与inputs生命周期；接线存在不代表该head已运行。

同一 stage 完整选择 `basic_unit_ownership` 与 `basic_unit_ownership_compile_contracts`，
policy要求各恰一次、无过滤器：前者与手工 basic validation/checker 比较完整事实和 provenance，
后者验证封闭字段、能力错配以及按值 Outcome 跨输入借用期的合法持有；不为其虚构借用限制。
CLI完整测试自动包含 `project_basic_ownership_cli` 的旧主干 human/JSON 全输出 oracle；
LSP 完整测试将真实 Unit 的 raw/LSP 诊断与逐 UTF-8 边界导航硬比固定观测，不由当前分析生成期望。

同一 stage 完整选择 `unit_single_source_analysis` 与 `single_file_fact_compile_contracts` 各恰一次、
无过滤器：前者保单内存来源的严格资格与恢复能力边界，后者保仍活跃的 raw facts 能力隔离及 iteration validator 合同。
旧 SingleFile 门面及 observer/HRTB 专属协议退役；封闭、能力及借用期由既有 Unit compile-contract targets 保留。
CLI 全输出 golden 与 LSP 完整 publication/UTF-16 definition/版本发送合同继续约束真实 Unit 消费者。

stage还完整选择 `const_owned_compilation_unit_view`、`const_owned_unit_view_compile_contracts`
及 `multifile_constant_ownership` 各恰一次，无filter。codegen完整测试含
`const_native_view_compile_contracts` 的实际公开native API正负编译对照；选择不等于执行。

## 双宿主 CI

`.github/workflows/ci.yml` 在 macOS 15 AArch64 与 Ubuntu 26.04 x86_64 运行 check、严格
clippy 和核心组合测试。fmt 只运行一次。组合测试执行 stage integration，并补跑核心和
stage 没有覆盖的 Guide litmus 目标。
同一双宿主 test job 通过 `check_integration.sh` 完整执行 `cargo test --locked -p lang-frontend --test ownership_iteration`，
不加测试名过滤器或细分路径条件，随现有Rust PR/main/dispatch门禁执行；不是frontend全量。
Rust 固定 1.96.0，check/clippy/test 使用 `--locked`。Linux 核心任务使用预置镜像中的
LLVM 21.1.8 与同版本 LLDB/Python 绑定，macOS 使用 `brew install llvm@21` 与系统 LLDB。
版本、工具或所需 SB API 缺失会使任务失败。Linux Preview 继续在 Ubuntu 24.04 验证发布 ABI。

PR 的普通文档变更保留路径豁免；全部 Guide、compiler-specs、scripts、workflow/LLVM action
变更触发 Rust 门禁。代码门禁成功后追加普通文档，可按 [SPEC-0293](../archive/specs/0293-pr-code-ci-reuse.md)
复用同 PR、同实际 merge base、同 head/merge 有效输入的真实 job 证据；汇总独立重验，不能只凭 workflow success。
base 取本轮测试的 GitHub 合成 merge 的第一父提交，同时核对第二父提交、事件 head 和 PR 身份。
归档更新的四个固定 roadmap 文件由每次 PR 的 docs 门禁验证生成视图与 conformance blocker
一致性，允许复用旧代码执行结果。复用不会为本轮生成新的 conformance 报告。
证据不可用保守重跑，docs 每次 PR 运行，跳过不表示本 head 再次执行或生成新 preview 包。
复用 required jobs 与 workflow 实际名称、OS 矩阵由 `test_pr_ci_reuse.py` 覆盖全部八组
路径开关组合与宿主策略；拒绝日志标明 run、attempt 及缺失或未成功 job，摘要保留首个候选拒绝原因。
修复后的 [PR #325 首轮完整 CI](https://github.com/Halckon/Koven/actions/runs/42170934428)
在 head `9a53c7cdfb4d8b21c7baad063eebbf578d9bdae1`、base
`c4ba670a76a567e1475deee47378fa791d25f419` 实际通过全部 16 个 job，含 editor、双平台
Rust、Preview producer/consumer 与物理证据。后续普通文档追加仍须核对同 base、同输入
指纹和最终独立复验；镜像 workflow 尚未接入该复用机制，其重跑不代表核心复用失败。
active/archive 的编号真源为 [Spec 冻结库存](../specs/inventory.md)；纯归档同步声明、正文与索引，
不再为编号修改 checker。严格解析器与生命周期检查仍在每次 PR 的 docs 门禁执行；无效声明使
docs 和最终汇总失败。parser/脚本、base 或其他代码输入变化仍按原证据规则保守重跑。
普通 PR 及主干推送按[宿主策略](ci-host-policy.md)决定是否需要 macOS；定时和手动运行完整双宿主。
feature/fix push 保留快速检查。最终汇总拒绝分类失败、必需 job 缺失或跳过、错误策略版本，
及合并 macOS D10/E2 作业中任一套未成功。独立 Preview consumer 等待对应 producer 并核验本次产物。
Linux sanitizer 不替换，Linux-only 也不能当作正式发布的双宿主证据。

独立的[手写 Rust 尺寸护栏](rust-size-policy.md)在所有上述事件运行，包含policy测试和基于
明确Git base的增长检查；纯文档PR也不能跳过它。其失败/取消/缺失/跳过均使汇总失败。

完整 codegen/CLI 测试保留 ELF、DWARF 行表、真实 link/run 和内存计数边界；macOS 已存在的
LLDB ignore 不扩大到 Linux。定向 frontend 仍不代表全量通过，known-gap 不代表功能完成。
本地与远端实际运行情况见 [SPEC-0239](../archive/specs/0239-linux-ci-gates.md)，不能由配置存在
推导 CI 已通过。

## 控制 frontend 成本

默认不运行 `cargo test -p lang-frontend`、frontend `--tests` 或
`cargo test --workspace --all-targets` 等会纳入 frontend 全量套件的命令。
Guide 启用或 Spec 完成状态本身不触发全量 Rust 测试；相关实现按上表验收。

Lexer/Parser/Span/AST/诊断/harness 等共享路径变化时，逐项选择受影响的普通套件与
matrix/stress/large 契约测试，不因它们耗时而省略必要覆盖，也不凭文件名建立永久快速白名单。
影响面仍无法界定时，记录缺口，不宣称完成验收；全量 frontend 仅在用户明确要求时运行。
Release 也必须公开所选覆盖范围与缺口，不能把定向结果称为全量通过。

已知测试名或已确认的过滤器可直接运行，并核对输出中的实际命中数；不确定过滤范围时，
先用同一目标和过滤器追加 `-- --list`。零命中不算通过，不为已知选择重复启动测试二进制。
修改新测试后先记录失败证据，实施后运行同一选择，按契约风险扩大到所在套件。

## 编译与测试并行

- 默认串行执行 Cargo 命令，让一个 Cargo 进程管理编译并行；同一切片多个 integration suite
  用重复 `--test <suite>` 合并到一次调用，避免多个进程争抢同一 target 锁。
- 多个互相独立的定向套件合并运行时使用 `--no-fail-fast`，一次收集各目标结果，避免首个失败
  阻止其余套件执行。存在前置依赖的验证仍分开安排。
  CLI 全包使用同一标志收集包内测试目标的失败；任一失败仍以非零状态阻止后续包与阶段执行。
  Unit 单文档恢复的七个 frontend integration target 显式并入既有 stage 批次，不扩大为 frontend 全量。
- 单个测试二进制内部使用 libtest 默认并行；仅在内存、进程或 native 工具资源紧张时，
  用 `-- --test-threads=<N>` 限制并行，并记录所用值。不要默认强制单线程。
- 文档检查、diff 检查可与 Cargo 检查并行。依赖前序产物的验证等待前序成功后运行。
- 不为并行测试复制多个 target 目录，也不同时运行多个全量 Cargo 命令；需要特殊隔离的
  测试遵循其已有资源约束。并行任务逐项收集退出码与结果，不能只报告最后完成的一项。
- 仓库 `.cargo/config.toml` 以 `[env] RUST_MIN_STACK = "8388608"` 给 cargo 运行的测试线程 8 MiB 栈
  （libtest 默认 2 MiB 不足以覆盖完整编译器路径）；生产 `kovenc` 在主线程编译，不依赖该设置。

## 记录与复用

同一源码、依赖、feature 和工具链状态下，覆盖相同契约的成功结果可以复用；记录命令、
目标/过滤器、实际测试数和结果。相关输入变化后重跑对应检查，不按每个文档勾选重复执行。
报告区分 passed、filtered、ignored、未运行、timeout；未运行项写明原因。

## 本机目标与工具前提

受支持宿主与目标选择以 [ADR-0026](../adr/accepted/0026-linux-x86-64-native-host.md) 为准：
AArch64 macOS 与 x86_64 Linux + glibc，仅编译并运行宿主目标，不提供交叉编译。

- 先检查 `LLVM_SYS_211_PREFIX/bin/llvm-config --version` 为 21.1.x；LLVM 开发库、动态库
  和所需 AArch64/X86 backend 必须可用。记录实际工具版本，不以 Rustc 自带 LLVM 替代。
- 生产与 CLI linker 测试通过宿主 C driver 链接：macOS `/usr/bin/clang`、Linux
  `/usr/bin/cc`。Linux 需安装 glibc 开发文件和系统 linker；无需固定某一种 `ld` 实现。
- 两个平台的 LLVM IR 插桩/计数测试都需要匹配 Clang 21，优先使用
  `LLVM_SYS_211_PREFIX/bin/clang`；缺失时 PATH 中的 `clang` 也必须兼容 LLVM 21 IR。
  不能把系统 C driver 能链接 object 当作它能读取 LLVM IR 的证据；macOS 普通 object
  链接测试仍使用系统 `/usr/bin/clang`。
- Linux DWARF 自动检查使用 `LLVM_SYS_211_PREFIX/bin/llvm-dwarfdump` 21.1（缺失时回退到
  PATH 中的匹配工具），验证实际 ELF 中的文件和源码行映射，并保留 native 执行断言；macOS 原有 `/usr/bin/lldb --batch`
  断点/运行验收保持。Linux 行表检查不证明调试器断点、单步或变量查看。
- 新宿主至少要有目标选择正反例、triple/DataLayout/object machine 一致性、真实 object/link/run、
  runtime 正反例与失败保留输出的证据。宿主条件过滤后的零命中不算该平台通过；只有 Linux
  环境时明确登记 macOS 未运行，不把保留 macOS 代码路径表述为完成回归。

## 本机恢复后的有界组合

`bash scripts/check_integration.sh`依次选择core、ownership_iteration、stage、尚未覆盖的guide_litmus、
真实CLI教程。独立stage/Guide入口保留，不增加任意skip开关。core包含lang-std源码资产，
组合为139个唯一frontend integration和23次Cargo调用；接线与失败传播由Python合同测试核验。
Parser 批次完整选择 `formatting` 各一次（无过滤器），保留词法/幂等检查并覆盖
[SPEC-0477](../archive/specs/0477-parser-formatter-difftest.md) 的首片 AST 往返；接线不等于 CI 已执行。
SPEC-0290 补齐 PR69 改动目标中的 23 个遗漏选择；stage policy 锁定相关 25 个目标
（含此前已选择的 2 个）各恰一次且不带过滤器。range/N1a 测试进入门禁不表示启用其语义，
脚本接线与 Python policy 通过也不表示新增 Rust 目标已实际运行。
直接依赖job无条件运行，required summary拒绝失败/取消/跳过/缺失；仅验证五成员四条直接声明边，
不推定第三方transitive、patch/config或lock新鲜度。editors与tutorial输入触发Rust矩阵。
编辑器语法变化另需 `npm ci --prefix editors/tree-sitter` 后执行
`npm run generate --prefix editors/tree-sitter` 与 `npm test --prefix editors/tree-sitter`。
前者必须与提交的生成产物一致；后者执行真实 CLI 完整 corpus 及 Python XML 树断言。
CI 独立 editor job 固定 lockfile 中 CLI 0.26.12，按 editor/对应门禁/词法调用规范输入触发，
main/manual 强制执行；失败或不合法 skip 均阻止 required summary。Rust fixture 交叉检查
不能替代此 CLI 验收。
本机结果见[恢复账本](../archive/development/recovery-local-delivery.md)，不能由接线推定实际CI通过。

## M4a native 检测首片

普通 codegen suite 包含 `native_sanitizer_tests::asan_instruments_generated_user_runtime_and_drop`，
在两个受支持宿主执行真实 Koven 资源计数、LLVM 插桩检查和属性关闭对照；不运行 macOS
sanitizer executable。定向命令为 `cargo test --locked -p lang-codegen --lib native_sanitizer_tests::asan_instruments_generated_user_runtime_and_drop -- --exact --nocapture`。

Linux x86_64 另运行 `python3 scripts/check_native_sanitizers.py --linux --artifacts /tmp/koven-sanitizers`，
产物目录必须不存在，`LLVM_SYS_211_PREFIX` 必须指向已安装的 LLVM21.1.8/compiler-rt。
LSan的clean/leak及检测开关都使用同一C worker入口，join完成后再进行默认根扫描；
保留原Koven LLVM与无参数main退出码，线程基础设施失败不能计作泄漏报告。
`python3 -m unittest scripts.tests.test_check_native_sanitizers`同时通过系统C编译器验证该入口
的调用次数、退出码、join和失败分流；这些本机C测试不替代Linux实际Koven LSan验收。
该入口复用 Cargo 现有 target，使用已缓存依赖的 `--offline` 精确选取一次导出测试；CI 在
正常组合测试之后运行。错误类别与退出状态共同判定，超时/缺工具/零匹配一律失败；失败
产物不清理，CI 无论成功失败均上传完整检测目录。地址测试禁用泄漏，LSan 独立执行，
SPEC-0331 的Resource provider另导出六份真实history的双入口12程序；Linux逐项ASan/LSan，
执行前落完整输入SHA账本，失败仍保留身份。该动态接线不改变macOS partial合同。
不得把关闭接线后普通崩溃当成检测成功。合同与未覆盖项见[0266](../archive/specs/0266-native-sanitizer-wiring.md)。

## E2 影子试点与正式门禁切换

[SPEC-0495](../archive/specs/0495-e2-two-source-ci-shadow-pilot.md) 通过独立非门禁工作流
`.github/workflows/ci-e2-shadow-pilot.yml` 与 `scripts/e2_two_source_shadow_pilot.py`
对 E2 两套 CI 套件（`e2-two-source-unit`：5 配置 / 179 条目；`e2-replay`：2 配置 / 14 条目）完成了双宿主冷/热与默认多核 A/B 实证；[SPEC-0496](../archive/specs/0496-formal-e2-ci-gate-switch.md) 在保留原 `scripts/check_e2_replay_ci.sh` 与 `scripts/check_e2_two_source_unit_ci.sh` 真源脚本不变的前提下，将 `.github/workflows/ci.yml` `Targeted Tests` 中对应两步切换为该已验证的 `candidate --candidate-jobs default --formal-gate` 执行器：

- 每套套件由独立清单（`scripts/e2_two_source_unit_manifest.json`、`scripts/e2_replay_manifest.json`）同时驱动基线臂（`baseline`，固定 `-j1`）与候选臂（`candidate`，支持 `manifest` `-j1` 或 `default` 默认多核），启动前自动校验与对应原脚本的配置、顺序和过滤器完全等价；不同套件与不同配置各自独立锁定产物，严禁跨套件或跨异构 feature 混用二进制或对账账本。
- 候选臂先用 Cargo JSON 唯一锁定匹配宿主三元组、`package_id`、`target`、`features` 与 `test`
  profile 的测试可执行文件（并强制校验同 target 不同 `features` 的可执行文件路径与摘要互异），再用真实 Cargo 启动探针（`target.<triple>.runner`）与直调启动探针核验
  工作目录、白名单 `CARGO_*`/工具链变量、动态库搜索路径与实际 `llvm-config`/`clang` 等价，不打印全量环境或秘密。
- 每条用例硬校验 `--list` 恰好命中 1 条、运行阶段实际执行恰好 1 次，保留预期失败分类与失败证据子串对照；
  CI 专属故障仅在真实 GitHub Actions 运行，本地仅使用 `--list-only`，禁止伪造 `CI` 或 `GITHUB_ACTIONS`。
- 双宿主（`ubuntu-26.04` 固定工具链容器与 `macos-15`）按 `(suite, arm)` 各用独立 `CARGO_TARGET_DIR` 与无前缀回退的精确缓存键，
  不恢复现网 `test` job 缓存、不互相恢复；现网共享 target 的步骤耗时仅作参考，不能与隔离冷跑直接相减。
  仓库变量 `KOVEN_E2_SHADOW_PILOT_DISABLED=true` 可零提交一键停用试点。

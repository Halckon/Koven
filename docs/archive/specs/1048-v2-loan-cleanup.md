# SPEC-1048：V2 调用借用与资源清理对照

> **性质**：变更合同与验收账本 · **状态**：done · **读取时机**：核对离线借用、资源实例和清理动作时 · **唯一真源**：本批范围与验证记录

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 2 类型化调用，Phase 3 所有权和清理的离线验证 |
| 批准依据 | 用户要求按 V2 路线持续推进并本地合流 |
| 前置 Spec | SPEC-1046 的 B04 和 A05 |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

按[实施路线](../../proposals/v2-kernel-roadmap.md)接续同轮调用图，检查调用过程中每个根的使用和退出时每个资源实例的去向。以名称和类型独立生成参考结果，之后读取同轮前端事实核对。复用已有源码、离线内核和清理轨迹，未支持、缺少可比较事实和实际差异分别报告。

## 2. 验收

- [x] B05 核对实参绑定与槽，区分复制、移出、共享、独占和两阶段接收者。验证求值、保留、激活和结束次序。覆盖直接整根、具名调用与嵌套读，含被拒绝的冲突。调换同型根和漏掉借用结束必须被发现。
- [x] B06 跨条件分支、替换、提前退出和回边核对资源实例，每次初始化分别计数。逐路径核对交付或逆序释放。漏清标志、错析构顺序和旧实例重复释放必须被发现。
- [x] A06 在两条线的共同范围核对参考轨迹、前端交付和清理事实，明确逐条证据可及范围。
- [x] C03 用独立路径检查验证清理计划，保留失败对照和枚举边界。
- [x] 定向回归、独立复核并同步证据。

## 3. 非目标

不更改 Guide、现有前端或 Refine 的资格及诊断，暂不启动生产接管。局部验证不推定所有路径等价。

## 4. 对照记录

在 `923082aad` 上接续 B04。先从同轮类型与绑定生成预期，再通过 `Unit::observe` 取正式判定。一次重放内共用同一份 `Source`。从仓库根目录运行 `cargo test --locked --offline --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml`，按下表选取 `--test`。

| 目标 | 结果与限制 |
|---|---|
| [b04](../../../scripts/loan_kernel/phase2_replay/tests/b04.rs)、`call_diagnostics` | 11 + 4 项通过。六份直线、分支与回边输入中三份接受并交付完整事实，三份以 L0131 拒绝。 |
| [b05](../../../scripts/loan_kernel/phase2_replay/tests/b05.rs) | 16 项通过。直接整根调用核对跟踪声明与槽的一一对应、根能力、类型、实参、`&` 标记和返回位置。零参调用也须核对进入和派发，普通实参须完成求值。未跟踪的复制只核对 E2。逐项核对 L0131、L0134、L0135 和来源。 |
| [b06](../../../scripts/loan_kernel/phase2_replay/tests/b06.rs)、`source_cleanup` | 10 + 127 项通过。逐出口核对资源根、构造块及语句、执行次数、交付和逆序析构。旧实例重用、双重清理、错序、同型根互换和跨轮混用均失败。重复交付在同一区间拒绝。替换样例只对照 `replaceIf`。 |
| [resource_trace](../../../scripts/loan_kernel/phase2_replay/tests/resource_trace.rs) | 2 项通过。双根直线样例正反两种选择均能核对所交付与保留的实例。错根或推迟第二个根的初始化仍能通过图内清理校验，槽位核验将其拒绝。独立检查六份输入的 12 条有界返回路径。 |

在两阶段接收者及嵌套调用中，源码侧验证预留、激活、逆序结束和交付的相对位置。E2 交付表和借用动作表仅能各自证序，`ObservedPerTable` 不证明跨表全序。普通独占实参等未发布结束动作的情形记为 `UnpublishedEnds`。拒绝路径核对契约和诊断，不承诺完整动作。复核中复现了标记误读、重复绑定、根能力错换、跟踪复制返回、漏计零参调用和初始化与调用错序。修正后复验及独立复审通过。

## 5. 清理与执行边界

- [标志重放](../../../scripts/loan_kernel/rust/tests/support/flow_paths.rs)复用 `uniform_returns` 中的逐步解释器。对 `scripts/loan_kernel/rust/Cargo.toml` 运行 `--test uniform_returns -- flow_flags::`，9 项通过。删除中间一轮出口、加入额外一轮、漏清标志、丢弃覆盖或作用域析构、同时立即释放均能检出。每块至多访问三次，前端的静态来源无法证明动态轮次。
- 普通所有权表只比较调用方整根交付和具名析构。条件移出原件有一笔交付，一项条件清理延后，另一根的无条件析构也未发布。显式 `else` 打印并在汇合后 `return` 的变体能再核对该无条件析构。两者均保留条件项缺口，未计作完整一致。
- [同轮准入](../../../scripts/loan_kernel/phase2_replay/tests/call_cleanup/prepared.rs)逐一核对原件和两种声明顺序的移交臂、动作位置及保留路径。三者普通验证均延后。只有显式空 `else`、公共 `return` 且先声明条件根时，`prepared_resource_refine_view` 才给出唯一调用方的准入证明。核对根、被调方、交付、缺失臂、普通析构和先后关系，反转保留路径的析构次序会失败。该接口无法给出 E3 最终动作。
- 用 SPEC-1046 的 macOS arm64 开发版 `kovenc`（SHA-256 前缀 `929e6708ffcd`）运行 [cleanup_drift_replay](../../../scripts/loan_kernel/cleanup_drift_replay.py)。原件 `check`、`run` 均以 2 退出并报告延后，提前返回正控通过。另跑 `--declaration-order`，空 `else` 加显式 `return` 下先声明被移出根时输出匹配，交换声明次序后仍延后。普通所有权表和最终原生入口分别验收。
- 同一工件运行两份既有替换语料，输出与各自 `.stdout` 一致。以 `STRAIGHT` 互换 `consume` 实参，输出依次为调用标记、被交付根和余下根。以 `LOOP` 分别传入 `(false, false)`、`(true, false)`、`(true, true)`，按轮输出 `b`、`a` 零至两次，最后各输出一次 `outer`。上述七例的 `check`、`run` 均退出 0。

本批合流时，Phase 2 离线宿主所选六个测试目标共 170 项通过。另有上文所列 9 项标志测试。七个目标均通过严格 Clippy，Phase 2 宿主通过全目标编译。独立复核后的构造实例、交付位置与清理顺序已定向复验。变更文件的 rustfmt、`git diff --check`、`python3 -B scripts/check_rust_sizes.py --base origin/main` 及 `python3 -B scripts/check_docs.py` 通过，保留五个既存尺寸例外。未运行全量测试、Linux 或远程 CI。未切换任何生产消费者。

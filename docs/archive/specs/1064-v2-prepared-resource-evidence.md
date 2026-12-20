# SPEC-1064：V2 条件资源的实际 SSA 与离线路径对照

> **性质**：变更合同与验收账本 · **状态**：done · **读取时机**：检查交付后空槽及保留路径的实际清理时 · **唯一真源**：本批范围及验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 2、3 离线对照和已验证 typed SSA 的测试消费 |
| 批准依据 | 用户要求按 V2 路线持续推进，优先功能合流并复用现有工作 |
| 前置 Spec | SPEC-1048、SPEC-1061 |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md)、[ADR-0032](../../adr/accepted/0032-ownership-refinement-layer.md) |
| 语言语义变更 | 否 |

## 1. Goal

按 [V2 路线](../../proposals/v2-kernel-roadmap.md) 复用同一份已准入的双根原生用例，以源程序的逐路径预期检查实际 SSA 中的交付及退出动作。分开记录普通所有权表、专用准入、实际 SSA 和执行输出。

## 2. 验收

- [x] 复用现有后端用例的原文。离线 B04、B05、B06 和 A06 核对两条路径、两个根、交付点和析构次序。明确普通表的缺项与专用准入，验证错误候选。
- [x] 测试中消费同轮真实的 prepared 产物，按边和实体核对实际目标与实参、保留和交付路径、出口清理及其顺序。交付路径的空槽不计为析构。错臂、错根、漏清理、错序等伪造动作应被发现。未准入变体保持拒绝。
- [x] 同源原生输出、定向回归和独立复核。报告能证实的动作及未覆盖的范围。

## 3. 非目标

不改变生产逻辑、E2/E3 接口、准入、ABI 或 Guide。不将一个用例的实际图形推广为通用 lowering 规则，不扩大接管范围。

## 4. 同一源码的两条路径

从 [原生测试](../../../crates/lang-codegen/src/ssa/lower_frontend_resource_deinit_tests_prepared_partial_resource.rs)提取[双根用例](../../../crates/lang-codegen/tests/fixtures/prepared-partial-resource/two-roots.ko)，与 `c58752d90` 中原内联文本逐字节一致，SHA-256 前缀 `c1bdeb4957fe`。入口 `run` 依次构造 original 和 unrelated。只对照同一份输入，各阶段在自己的分析轮次中重建标识。

| 条件 | 交付 | 调用方退出时的责任 |
|---|---|---|
| 真 | 将 original 按值交给 sink，由被调方负责析构 | 仅清理 unrelated |
| 假 | 无交付，两个根仍在调用方 | 先清理 unrelated，再清理 original |

[A06](../../../scripts/loan_kernel/phase2_replay/tests/resource_trace.rs)对真臂追加一次原根清理、颠倒假臂的析构次序，均能发现。旧参考入口限定调用方名 atJoin，改用本例的 run 后，原 B05 仍因条件资源延后与动作目录并存而拒绝。

- [B05](../../../scripts/loan_kernel/phase2_replay/tests/call_loans/observe.rs)在整轮无动作目录时只验证交付，有目录时核对本轮来源、唯一性与调用动作。两张表各自核对顺序。旧无目录输入继续返回 `DeliveriesOnly`。
- [B06](../../../scripts/loan_kernel/phase2_replay/tests/call_cleanup/prepared.rs)分别核对普通表、动作目录和专用准入。普通分析仍然延后，有一笔交付、一个无条件析构和一项条件责任。唯一同源 `Partial` 目录在这两个根和公共返回点上只记录 unrelated 一次。专用视图仅为 run 发布一行，核对目标、根、缺失臂和返回点。静态动作表没有给出两条路径的完整析构次数。

## 5. 已验证 SSA 的逐边对照

在[原生测试](../../../crates/lang-codegen/src/ssa/lower_frontend_resource_deinit_tests_prepared_partial_resource.rs)中，从同一次普通所有权分析的恢复产物取得专用视图，并调用原生发射使用的 `prepared_resource_unit_program`。测试核对该次生成的程序。后续目标文件发射使用同一份前端产物重新降低，实际输出单独比对。

- 沿 run 的布尔形参读取及真假边，追溯两个构造产生的实体。真臂只将 original 交给选定的 sink，校验 sink 清理自己的形参，并向出口传空槽。假臂把 original 包入可空槽。公共出口先清理 unrelated，再清理条件槽。仅在保留路径上，后者会析构 original。
- 实验中分别交换真假边、交换真臂或假臂的两个同类型输入、把条件槽的 `Drop` 换成只消费实体的 `Consume`、交换两次清理的顺序，通用 `verify_program` 对五份变体均未报错。把 sink 换为签名不同的 run 时，通用校验报告 `OperationContract`。源码对照能区分六种错误。测试只要求原图通过通用校验，保留对每种错误的独立拒绝检查。
- 独立复核又发现，保持两次清理的相对顺序，将它们一起挪到公共输出之前，原对照仍会接受。已先复现再要求两个指定清理紧邻本例的公共返回。另按最终槽在出口块形参中的位置逐边核销空值和包装值，交换该列的两条输入须被发现。共八个故障对照。后两例单独核实来源检查，未测变异图的通用 verifier 结果。

## 6. V1 隔离预演

复用 [SPEC-1058](1058-v2-call-evaluation.md) 的五文件补丁和 [#922](https://github.com/Halckon/Koven/pull/922) 的 `91dd898e3`。核对隔离副本的生产输入、清单以及五个投影文件摘要后，离线构建调试版 CLI。将隔离版 `eb0e9577157d` 与当前 V2 版 `24663eb4bbff` 分别用于七份相同输入。两份程序的退出状态、输出和影子结果一致。各自覆盖 23 个函数，22 个一致、1 个范围外，影子无分歧。

| 输入 | 两版的实际结果 |
|---|---|
| 双根用例，显式空假臂且 original 先声明的对照 | `check` 和 `run` 均成功，分别匹配 63、71 字节的预期输出 |
| 条件移出原件，显式空假臂且 unrelated 先声明的对照 | 所有权事实延后，两个命令均退出 2 |
| CB-01 重复调用，CB-03 持有式标量回调 | `check` 成功，原生构建均停在 `UnsupportedNode`。CB-01 的 probe 仍在影子范围外 |
| CB-02 条件持有者回调 | 复用 integration 工作树的未跟踪原件，SHA-256 前缀 `300d0684c798`。五个函数影子一致，两个命令仍因所有权事实延后而退出 2 |

回调原件身份见 [SPEC-1049](1049-v2-shadow-origins.md)。本次只测这些原件，没有据此判定其他回调形状，也未合入 V1 分支。

## 7. 合流验收与限制

- 离线宿主选取 b05、b06、resource_trace，分别通过 18、14、8 项，严格 Clippy 和该宿主全目标编译通过。
- 在 `f3b4e2f70` 对应的合流源码上用 `scripts/run_codegen_default_tests.sh` 选择双根实际 SSA、普通部分移动延后和同名泛型 ABI 三项，均通过，另有 4,287 项未选。双根测试包含八项变异、实际链接执行和拒绝不透明尾部。独立复核确认补充的两个变异命中对应检查。后端库和测试严格 Clippy、改动文件格式、差异与尺寸检查通过，4,380 个手写 Rust 文件中保留 5 个既有超限。
- 同一版 `kovenc` 分别运行原件和对调两次 run 调用顺序的控制组，`check`、`run` 均为 0，路径输出顺序同步变化。替换公共尾部为额外调用或交换资源声明的两个变体都因所有权事实延后而退出 2。
- [影子门禁](../../../scripts/check_ownership_shadow.py)最低一致数随原文独立入库由 2,356 提到 2,359。实测 828 份输入、2,363 个函数中 2,359 个一致、4 个范围外，零分歧及门禁错误。另有 118 项未比较、21 项无报告。[与 1058 相同的三份输入](1058-v2-call-evaluation.md)有报告后退出 2。门禁自身 17 项单测通过。

本批没有新增生产入口或更改语言行为。仅验收上述输入和指定宿主的定向检查，未运行全套测试、远端 CI 或跨宿主发布验收。

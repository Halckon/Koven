# Unit 管线退役阻塞账本

> **性质**：本地实现差距与暂留清单，非规范 · **状态**：current · **读取时机**：评估 D10/E2/E3 收口或删除旧入口前 · **唯一真源**：本页列出的源码见证、测试与 Git 快照

2026-11-24 对照本地三线集成候选 `3bd6456e`；对应 D10 `0d4ee3d7`、E2 `ddbc537b`、
E3 `d4f6c4df`。这是本地账本，不是 main 的交付或远端 CI 结论。只登记已经确认的阻塞，
不把未重核的旧用例全称为缺陷，不把设计未授权的能力当成待放行。

| ID | 暂留或尚缺 | 精确源码与实测边界 | 销账所需的证据 |
|---|---|---|---|
| D10-01 | 循环上不同闭包环境及其借用来源的运输 | [phi_edges.rs](../../crates/lang-frontend/tests/ownership_iteration/phi_edges.rs) 的 `loop_phi_completed_body_edges_use_the_replacement_environment`：fallthrough / continue / break 在 Unit 所有权阶段均为 L0164。 [phi_source_replay.rs](../../crates/lang-frontend/tests/ownership_iteration/phi_source_replay.rs) 的两路在轮次局部来源上报 L0135。两类不可混为一项简单放行。 | 分别确定合法范围。对合法原源，验证实际边上的环境与来源身份、被替换值的终止和清理；不能把原正例仅改成负例。 |
| D10-02 | 分支闭包合流、嵌套环境、借用 callable 实参 | [conditional_cleanup.rs](../../crates/lang-frontend/tests/ownership_iteration/conditional_cleanup.rs)：三项 `chosen()` / `invoke(chosen)` 变体以及内层条件或 `previous` 快照变体通过前端、SSA 拒绝；branch-local closure chain 在前端报 L0135。 [enclosing_leaf_snapshots.rs](../../crates/lang-frontend/tests/ownership_iteration/enclosing_leaf_snapshots.rs) 另保留嵌套 callable 环境见证。 | 对照原闭包、实际捕获来源、未选分支不读取的条件、终止及析构顺序。不同环境布局不能仅靠放宽同型合流条件。 |
| D10-03 | 旧前端公开入口及实例级清理见证暂留 | `resolve_names`、`check_types`、`check_ownership` 未退役。单文件最终类型准入 `complete_file_types` 与返回类型已退出候选的生产公开面。旧实例地址／槽位断言仍由 [crate 单测](../../crates/lang-frontend/src/ownership_checking/legacy_map_replacement_tests.rs) 独立覆盖；共享闭包测试 harness 与 [Map 集成矩阵](../../crates/lang-frontend/tests/map_closure_lifetime_matrix.rs) 使用 Unit。恢复 AST 不再是旧 API 阻塞，见表下注。 | 保留原用例的实际动态环境之 formation／slot／end 身份，不用仅有清理顺序的 Unit 断言代替。删公开入口前复查全仓消费者，共用实现另保留。 |
| E2-01 | 普通借用来源进入 Range carrier | `rangeView(id(xs), 0, 1)` 仍报 L0164。普通同步借用见证覆盖 Owned-result consumer；不等于 Carrier 接手来源。见 [同步 Borrow 实参边界](synchronous-borrow-result-arguments.md#保持的边界)。实验性 DirectRange 有独立本地分支，不在本集成头或默认能力内。 | 独立证明实际 source loan、carrier 的接管及唯一终止，再用普通入口验证；不以 opt-in 的封闭正例代替生产合同。 |
| E2-02 | 后序实参提前终止时的借用交接 | [List handoff 定向回归](../../crates/lang-codegen/src/ssa/borrow_result_contract_tests/range_custody_leaf_reference.rs)：直线 `observe(id(xs)); consume(xs)` 可执行；后序实参含提前 `return` 的组合在所有权阶段仍报 L0164。 | 证明真实提前出口先结束结果及上游借用，再释放 backing owner，且不执行未发生的调用；正常边仍保留原释放与传递顺序。 |
| E3-01 | 普通 Unit Compatibility 函数体仍有生产消费者 | [E3 对账](ownership-refinement-status.md)：原样借用 receiver 双调用仍走 Compatibility。原来可空主值分支内替换的固定普通 class + Map/Rc 混合源已局部迁至 Refine；带显式 deinit 的同形变体前端仍 deferred。固定样例通过不代表整个兼容家族已无消费者。 | 无强制路由地对比原始混合源码的路由、SSA/LLVM 及必要的 native 行为；只有证明对应消费者消失才能删除旧函数体路径。共享类型、闭包、常量设施另行区分。 |

D10 本次按 [ownership_iteration](../../crates/lang-frontend/tests/ownership_iteration.rs) 内直接或经
helper 调用旧 `checked()` 的命名测试清点为 **65 项 / 16 个模块**。一个测试可包含多个原源码变体；
这不含该目标内的 Unit-only 用例，也不等于全仓只剩这些旧入口调用。D10-01、D10-02 的
本次旧源探针共 11 个原样变体：6 个停在所有权、5 个停在 SSA lowering，均未达 native；
这不是 11 个独立语言缺陷或 65 项的全量复验。

D10-03 更正：`118f74ba` 已把 `error_nodes_do_not_create_ownership_cascades` 迁到
`analyze_unit_recovery`，MemoryDocument 与 Rooted 都复验通过。普通严格入口仍拒绝 malformed
输入，恢复入口单独保留原「无额外所有权级联」断言。Map 六种替换／退出组合仍各跑两种
Unit 布局；原旧实例地址／槽位 oracle 移到既有 core 单测流程，保留同一组原源码与断言。

D10-03 另有一个需分开判断的旧用例：`call_entry_transports_owned_opaque_function_without_guessing_a_lambda`
中的 `own cb: move () -> Unit` 能通过严格 Unit 前端，但入口规划在该参数上报
`UnsupportedNode`。[ADR-0034 §4](../adr/accepted/0034-refine-closures-and-callable-views.md#4-value-位置保留-concrete-identity)
明确将 Value callable 参数排除在现有 ABI 外。旧的环境身份与 `CallReturn` 清理断言暂留；
不能把入口拒绝当作这两项断言的等价迁移，也不为退役而打开 owned ABI。无 `own` 的 Borrow
变体走同一 ADR 的非拥有 callable view，单独验收。

E2-02 的独立实验（`f282501a`，未纳入本集成）只对原用例的精确调用形态推导前端资格，
不再借助测试开关放行。MemoryDocument 和 Rooted 两种输入验证了同一提前出口的动作顺序：
先结束子借用，再结束交接保留的上游来源，最后释放 backing owner；正常调用交接仍存在。
独立实验的 `1fc600c8` 已在 macOS 验证同一源码从普通 Refine 生成 SSA、LLVM 与 native：
提前边按实际跨块实体结束结果和来源借用后释放 backing owner，不调用外层函数；正常边调用
consumer、结束同一对借用、再把同一个 owner 移交给后续调用。原直线 native 对照和前端相邻负例
仍通过。实验尚未纳入此集成，此处的严格入口仍报 L0164；范围仅为已证明的调用形态。

规格与例外以 [SPEC-0341](../specs/active/0341-shared-lowering-core.md)、
[同步 Borrow 实参](synchronous-borrow-result-arguments.md) 和 [E3 当前对账](ownership-refinement-status.md)
为准。本清单不重复追踪已闭合的性能切片、纯命名清理或已明确不属于当前 Phase 的能力。

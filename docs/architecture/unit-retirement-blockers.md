# Unit 管线退役阻塞账本

> **性质**：本地实现差距与暂留清单，非规范 · **状态**：current · **读取时机**：评估 D10/E2/E3 收口或删除旧入口前 · **唯一真源**：本页列出的源码见证、测试与 Git 快照

2026-11-24 对照本地三线集成候选，包含 D10 闭包槽迁移 `7ac2ff75` / `97bfb279`、
E2 标准库同步 Range 用例 `ab7414be` 及 E3 借用接收者迁移 `20c5f44b`。
这是本地账本，不是 main 的交付或远端 CI 结论。只登记已经确认的阻塞，
不把未重核的旧用例全称为缺陷，不把设计未授权的能力当成待放行。

| ID | 暂留或尚缺 | 精确源码与实测边界 | 销账所需的证据 |
|---|---|---|---|
| D10-01 | 循环上不同闭包环境及其借用来源的运输 | [phi_edges.rs](../../crates/lang-frontend/tests/ownership_iteration/phi_edges.rs) 的 `loop_phi_completed_body_edges_use_the_replacement_environment`：fallthrough / continue / break 在 Unit 所有权阶段均为 L0164。 [phi_source_replay.rs](../../crates/lang-frontend/tests/ownership_iteration/phi_source_replay.rs) 的两路在轮次局部来源上报 L0135。两类不可混为一项简单放行。 | 分别确定合法范围。对合法原源，验证实际边上的环境与来源身份、被替换值的终止和清理；不能把原正例仅改成负例。 |
| D10-02 | 分支闭包合流、嵌套环境、借用 callable 实参 | [conditional_cleanup.rs](../../crates/lang-frontend/tests/ownership_iteration/conditional_cleanup.rs)：三项 `chosen()` / `invoke(chosen)` 变体以及内层条件或 `previous` 快照变体通过前端、SSA 拒绝；branch-local closure chain 在前端报 L0135。 [enclosing_leaf_snapshots.rs](../../crates/lang-frontend/tests/ownership_iteration/enclosing_leaf_snapshots.rs) 另保留嵌套 callable 环境见证。 | 对照原闭包、实际捕获来源、未选分支不读取的条件、终止及析构顺序。不同环境布局不能仅靠放宽同型合流条件。 |
| D10-03 | 旧前端公开入口及实例级清理见证暂留 | `check_types`、`check_ownership` 未退役。单文件公开 `resolve_names`、最终类型准入 `complete_file_types` 与其返回类型已退出候选的生产公开面；Unit 仍复用 crate 内逐文件名称解析。旧实例地址／槽位断言仍由 [crate 单测](../../crates/lang-frontend/src/ownership_checking/legacy_map_replacement_tests.rs) 独立覆盖；共享闭包测试 harness 与 [Map 集成矩阵](../../crates/lang-frontend/tests/map_closure_lifetime_matrix.rs) 使用 Unit。恢复 AST 不再是旧 API 阻塞，见表下注。 | 保留原用例的实际动态环境之 formation／slot／end 身份，不用仅有清理顺序的 Unit 断言代替。删公开入口前复查全仓消费者，共用实现另保留。 |
| E2-01 | 普通借用来源进入 Range carrier | 本地已打通固定直线的短期消费与显式 `borrow val`：普通应用可写 `observe(take(id(xs), 1))`，也可把同样的 `take` 结果绑定后使用。真实 `id` 的两级来源持续到消费或绑定结束；提前移动原 owner 仍拒绝。见 [内联 Range](synchronous-borrow-result-arguments.md#本地候选range-的内联借用来源)。 | 对计算边界、循环、提前退出、返回 Range 或多条来源独立验证实际交接和逐路径终止；固定直线通过不等于这几项或远端验收完成。 |
| E2-02 | 后序实参提前终止时的借用交接 | [List handoff 定向回归](../../crates/lang-codegen/src/ssa/borrow_result_contract_tests/range_custody_leaf_reference.rs)：直线 `observe(id(xs)); consume(xs)` 可执行；精确形态的后序实参裸 `return` 已进入本地候选，其余形态未放宽。 | 对新形态独立验证真实提前出口的借用、owner 及正常边身份；不能套用单一调用原型的证明。 |
| E3-01 | 普通 Unit Compatibility 函数体仍有生产消费者 | [E3 对账](ownership-refinement-status.md)：原样借用 receiver 的同方法无实参双调用在本地已迁至 Refine；同一借用根的三次、异方法双调用与带标量实参双调用仍走 Compatibility。可空主值分支内先替换的固定普通 class + Map/Rc 混合源（具名同型替换及非泛型、非 Resource 的 `x = null` / 同型空主构造）已局部迁至 Refine，先读取旧 payload 的清空变体仍走 Compatibility；带显式 deinit 的同形变体前端仍 deferred。普通非 Resource class 固定的构造器实参混合 return/break 也已本地迁入 Refine；两臂都继续的近邻仍走 Compatibility。固定样例通过不代表整个兼容家族已无消费者。 | 无强制路由地对比原始混合源码的路由、SSA/LLVM 及必要的 native 行为；只有证明对应消费者消失才能删除旧函数体路径。共享类型、闭包、常量设施另行区分。 |

D10 本次按 [ownership_iteration](../../crates/lang-frontend/tests/ownership_iteration.rs) 内直接或经
helper 调用旧 `checked()` 的命名测试清点为 **63 项 / 16 个模块**。一个测试可包含多个原源码变体；
这不含该目标内的 Unit-only 用例，也不等于全仓只剩这些旧入口调用。该批仍用 Single 类型和所有权检查保留原见证；名称阶段换为公开 Unit 路由，保留其真实局部符号身份，退役直线原例后，剩余 134 项前端测试全过。D10-01、D10-02 的
本次旧源探针共 11 个原样变体：6 个停在所有权、5 个停在 SSA lowering，均未达 native；
这不是 11 个独立语言缺陷或剩余测试的全量复验。

D10-01 另核 `sibling_source_loans` 的两个原顺序：严格 MemoryDocument 与 Rooted 都在两处
捕获 `xs` 上报 L0135，并共同标注循环体内原声明。旧合同要求两个动态环境各有借用槽，
但根是同一轮次的 `xs`，须等最后调用才唯一释放。循环外先形成的单闭包对照不提供这些
证明；不能把词法作用域拒绝当成旧正例已迁，也不在本批默认引入跨作用域延长。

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

同一 ADR 边界也卡住 [旧 pending-callee 两个用例](../../crates/lang-frontend/tests/ownership_iteration/call_entry_and_pending.rs)：
`f(consume(f))`、以及仅一个分支执行 `consume(f)`，均通过严格 Unit 前端，实例规划
在移交给 `own` 参数的实参 `f` 上报告 `UnsupportedNode`。只把 `consume` 改成 Borrow
仍在 lambda 的 Unit 型参数 `arg` 上拒绝。这两个拒绝都发生在外层调用前，不能证明旧用例
断言的「不发布已转移闭包的 CallEntry 环境」。原两项清理断言继续保留。
另有标量 Borrow 对照通过普通 Unit SSA、LLVM 和 macOS native：直线调用使用原闭包实体；
分支两边都将该实体传到合流参数，实际调用与唯一后续 drop 使用同一合流参数。不以该邻近
正例替代两个旧 owning 源的断言。

D10-02 的另一个独立见证是旧 `pending_temporary_capture_loan_end_names_its_created_environment`。
对原样 `(if (flag) ({ read(xs) }) else ({ read(ys) }))()`，两个严格 Unit 输入的 ownership
均无诊断且识别两处捕获，但 planner 把两个来源的清理排在条件分支出口，未发布外层调用的
逐环境捕获结束证据。当前普通 Refine 不准入这种 computed callee，未发现可执行错误。
在迁移旧测试前，需要保留实际选中环境直到调用点，证明其各自的来源及清理，不可把
条件分支的两个不同布局合流为一个无来源的环境。原 Single 见证仍保留。

D10-01／02 另复核六个原本要求 Single 整体延后的环境运输用例。严格 MemoryDocument 与
Rooted 前端中，共享捕获的一个原用例在 `xs`（闭包内借用处）报 L0164，不发布迭代、drop
或 loan。其余五个前端已发布迭代事实，但经普通 MemoryDocument SSA 入口仍各自拒绝：

| 原测试位置 | 具体形状 | 当前卡点 |
|---|---|---|
| [nested_instance_replay.rs](../../crates/lang-frontend/tests/ownership_iteration/nested_instance_replay.rs) | 具体 lambda 与 opaque 参数混用 | `own cb: move () -> Unit`，与 owned callable Value 参数 ABI 另算 |
| 同上 | 具体 lambda 与函数返回的 callable 混用 | 捕获 `g` |
| [recursive_capture_graph.rs](../../crates/lang-frontend/tests/ownership_iteration/recursive_capture_graph.rs) | 同一个 owner 分别进入互斥的两条父环境路径 | 捕获 `base` |
| 同上 | 同一 lambda 的两次动态形成经两条父环境路径共存 | 捕获 `first` |
| 同上 | 同一共享捕获经两条父环境路径共存 | 前端 L0164，捕获 `xs` |
| [enclosing_leaf_snapshots.rs](../../crates/lang-frontend/tests/ownership_iteration/enclosing_leaf_snapshots.rs) | enclosing 环境内运输已知与 opaque 叶子 | enclosing thunk 内的 `move { base() }` |

五项 SSA 结果都是 `UnsupportedNode`；未产出可验证 SSA、LLVM 或 native。前端通过不代表
环境运输等价，也不能把不同卡点合成一个放行条件。这六个原 Single 见证均保留。迁移前需在
实际运行边上核对父子环境、互斥条件与同一源码 lambda 的不同实例，不把上述拒绝冻结为新正例。

D10-01 进一步区分了两个没有条件 RHS 的替换原例：
[phi_edges.rs](../../crates/lang-frontend/tests/ownership_iteration/phi_edges.rs) 中的
`loop_phi_entry_writes_actual_owner_and_initializes_absent_origins` 与
`skipped_outer_branch_does_not_read_uninitialized_loop_phi_selectors` 均在普通 MemoryDocument
前端对循环中的新共享捕获 `ys` 报 L0164。即使每次都赋同一个 lambda，原闭包与替换闭包
仍需分别覆盖零轮、至少一轮和外层跳过循环；跳过分支不得读未初始化的循环选择状态。
[phi_layout.rs](../../crates/lang-frontend/tests/ownership_iteration/phi_layout.rs) 原样的外层
Borrow 元素变体不在此前端拒绝之列，却在内层替换的 `{ read(n) }` 处报 SSA
`UnsupportedNode`；必须证明两层迭代的原元素借用与内层替换清理，而不是把元素变为拥有值。

D10-02 中两个只有一个静态候选的原例见
[enclosing_owned_captures.rs](../../crates/lang-frontend/tests/ownership_iteration/enclosing_owned_captures.rs)：
用于只读 `read(xs)` 与消费 `take(xs)` 的叶子各跑一次，普通 MemoryDocument 入口均通过前端，
并在 enclosing thunk 的 `move { base() }` 报 SSA `UnsupportedNode`。此差距不依赖
多布局合流，不能用同一只读 reborrow 正例代替两个原例；需要分别保全捕获槽的 owner 和释放
身份，消费场景另验证调用后不重复释放。这五个原 Single 见证均继续保留，未达到 LLVM 或 native。

D10-02 已迁移同轮使用的直线原例 `moved_closure_with_iteration_capture_can_finish_in_the_same_body`。
[同源 Unit 测试](../../crates/lang-codegen/src/ssa/guarded_capture_unit_retirement_tests/mutable_iteration.rs)
用不同 SSA slot 表示已结束的薄指针和本轮真正调用的闭包；验证当前元素 `n`、内层 `g`、外层
`f()` 的实际身份，调用返回后先析构外层环境、结束元素的子借用，再结束本轮元素，之后才退出。
零轮、非空两条原生路径验证未凭空创建环境、分配只释放一次。不放开 `continue`、后续使用或条件布局。
旧 Single 对应直线测试已删除，50 项定向后端及 134 项前端测试通过。

[条件原例](../../crates/lang-frontend/tests/ownership_iteration/capture_escape.rs) 两种 Unit 布局
均通过前端，但到 `break` 才列出内层捕获 drop，未证明「仅选中捕获分支时在 `f()` 返回结束
元素 loan」。普通 MemoryDocument SSA 仍在 `g` 报 `UnsupportedNode`，未到 LLVM/native。
条件版旧断言保留：不能用静态捕获和 drop 位置代替选中环境的实际借用结束。

[Unit checker 观察](../../crates/lang-frontend/src/ownership_checking/compilation_unit/dataflow/tests/selected_capture_probe.rs)
区分赋值后两个实际臂的 lambda ID：只有捕获臂形成 `n` 的共享 loan。汇合状态中 `f` 保留两种可能的
内层来源，正常 `f()` CallReturn 移除 checker 的捕获 loan，而 `break` 进入时当前元素权限仍活跃，
由该退出边结束。这不构成逐路径的后端清理凭据：合流时 loan 只保留“可能活跃”，未保留可消费的
分支条件；不能凭该集合发布无守卫的结束事件。

最小待定接口在 Unit 前端的 drop planner 内部。语义 checker 的合流状态只是活跃借用的并集；
`merge_value_states` 又以最后到达的臂为基底，仅当来源一致时保留 `closure_asap`，
不能把基底里的单一 `closures[g]` 当作真实选中环境。现有 `SharedCaptureEnd` 用具名源
owner 描述捕获结束，也不适合表示仅借用的迭代元素。两者均不能用作这条路径的守卫证据。

首个可验收形态只接受同一轮内的双臂分支：一个真实 `if/else` 两臂各提交对同一局部
`g` 的一次替换；后续唯一的外层 `f` 形成并直接调用，再执行同轮无条件 `break`。
在两个臂各自的实际提交后保留独立 continuation，身份由控制表达式、真实入边、当前 provider、
`g` 的不同具体环境及其当前捕获给出。捕获臂传递已建立的元素子借用，空臂不得凭并集产生
子借用；两臂都将当次选中的环境交给各自的 `f`，分别在正常 `f()` 返回时仅清理一次，
然后沿 `break` 结束元素和 provider。只有两臂都不再持有该环境或子借用时才合流。
该证据可先仅供前端判定使用，不改公开类型或旧入口，也不授权 SSA 准入。

前端验收需要拒绝交换臂、替换环境身份、对空臂伪造结束、把结束从 `CallReturn` 移到
`break`、添加第二次赋值或可跨回边的用途；并检查零轮不形成环境、不调用且没有捕获
结束。后端实现应另行验证两臂的实际 CFG、SSA/LLVM 及运行输出；不能重新求值条件或按
逻辑函数类型合并不同具体布局来满足这组用例。

同片直线近邻 `var f = {}; f = ({ read(xs) }); f()` 已走默认 Refine；
[原借用 List 的释放与旧薄指针身份](borrowed-closure-escape.md#单轮迭代中替换闭包)有实际 SSA/native 证据，
但它原本就不依赖旧入口，不冲减上面的旧测试数。
[两条分支捕获同一个 List 的原例](borrowed-closure-escape.md#同一来源不等于同一个闭包实例)
另需跨循环保留各自具体环境，不能由这两个直线正例销账。

D10-02 另有一个不依赖分支、循环或 opaque callable 参数的独立边界：
[`owned_nested_capture_facts_keep_the_moved_slot_identity`](../../crates/lang-frontend/tests/ownership_iteration/capture_owner_identity.rs)
的原样源码先将 `xs` 移入 `outer`，再从该环境的实际槽位移入 `inner`。普通 MemoryDocument
前端无诊断或 deferred，但 Unit SSA 在 `move { read(xs) }` 报 `UnsupportedNode`，未生成 LLVM。
现有[内层借用用例](../../crates/lang-codegen/src/ssa/guarded_capture_unit_retirement_tests/nested.rs)
只从外槽重借，不能替代这项旧见证。当前 [closure ABI](../adr/accepted/0009-concrete-closure-internal-abi.md#llvm-表示与调用)
不将环境所有权交给 thunk；须先明确如何合法移出该槽、调用能力与空槽的清理规则，再验证
原槽不重复释放以及不同实际环境实例不串槽。原旧测试保留，不放宽 SSA 准入。

已迁移原 `loop_phi_layout_keeps_owned_root_in_elvis_null_rhs`：双 Unit 前端证明
`read(x)` 借用原参数且回边不释放；Refine Verifier 对照实际 wrapper 从入口运输到 header、
body、backedge 与 exhaustion，跳过循环时单独结束原 wrapper。非空边只 take 原 payload，
与 fallback 结果汇入同一 SSA owner 后唯一释放。macOS native 覆盖非空、空且跳过、
空列表零轮和空且多轮，共五个实际 allocation 各释放一次；旧 Single phi 见证由当前
Unit 实际边和原借用、清理证明接替。适用于 sole owned nullable 参数的第一条且唯一
`val` 初始化、普通非泛型非 Resource class 与同结果类型 `if/else` RHS；不是任意 nullable
operand 或多 owner CFG 准入。

E2-02 的已证明切片纳入本地候选，不扩大到任意 CFG 或 loop。MemoryDocument、Rooted
以普通入口验证同一提前出口和正常路径。提前边先结束子借用、再结束上游来源、最后释放
backing owner，且没有外层调用；正常边调用 consumer、结束同一借用链、再把原 owner 移给
后续调用。caller 按源限定调用 ID 索引，不按每个匹配调用重扫文件根；相邻调用方的退出证明
互相独立。其余前缀仍由原准入约束拒绝。进一步边界见
[同步 Borrow 实参](synchronous-borrow-result-arguments.md#本地候选后序实参裸-return)。

规格与例外以 [SPEC-0341](../specs/active/0341-shared-lowering-core.md)、
[同步 Borrow 实参](synchronous-borrow-result-arguments.md) 和 [E3 当前对账](ownership-refinement-status.md)
为准。本清单不重复追踪已闭合的性能切片、纯命名清理或已明确不属于当前 Phase 的能力。

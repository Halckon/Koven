# 所有权细化层终态差距快照

> **性质**：当前实现事实审计 · **状态**：current · **读取时机**：判断 E3 是否只剩薄壳或识别残余函数体 lowering 时 · **唯一真源**：下列精确输入的代码与测试，语言/Phase 权限从属 Guide

## 输入与结论边界

**查当前进度请先看[E3 对账](ownership-refinement-status.md)。** 第 2 节是初次审计，不能直接当作待办。

首轮代码输入：`89b57bb81556d0a52e6e02a43469830dba29dfd1`，已包含 main
`51a3aad36bd754c268a05c26c8dd0b80940286cb`；对应 Draft PR #423 的初始候选。
本页是第一轮路由与代表性源码审计，不是全部合法程序的穷尽证明，也不代替后续 head 验收。
初始审计未改生产代码、准入、诊断、ignore 或 Spec 验收条件；后继主干集成见 §7。

结论：refine 的两段式主体与大量家族迁移已落地，但**仍有实际生产兼容 lowering，
不只是物理薄壳**。按 [ADR-0032](../adr/accepted/0032-ownership-refinement-layer.md)
终态合同，全部家族迁完后还应删除迁移预检与旧函数体路径；不能由归档数量推导完成。

## 1. 实际分流与不可按目录删除的基础设施

- `ssa/refine.rs::route` 在 `accepts` 不通过时返回 `Compatibility`；接受后才选 Refine。
  `ForcedPerFamily` 和 `with_per_family_lowering` 仅在 `cfg(test)` 存在。
- `ssa/refine/subset.rs::accepts_with_loop_route` 同时检查 signature、body、drop 支持、循环条件，
  最后仍要求 nullable/migrated、有界 receiver/named/temporary call 或已批准的直线标量触发条件。
  因此“不触发迁移”与“构造本身不受支持”是不同原因。
- `ssa/unit_lower/orchestrate.rs::lower_unit_impl` 的 route/continue 后仍构造
  `UnitExpressionLowerer`；`unit_lower.rs::lower_expression` 实际分派 literal、name、call、
  assignment、if/when 与跳转，不是转发空壳。
- `unit_lower/cfg.rs::{carry_pending_operands, merge_unit_exits}`、`borrow.rs`、
  `call.rs`、`call_lifetimes.rs` 等仍有实体/生命周期状态处理；不能把文件存在等同每个分支都活跃。
- 同目录也混有必须保留或独立迁移的共享基础设施：`constant.rs` 的公开 Unit 入口，
  `type_plan.rs::intern_body_scalar_types` 和 `type_lower.rs` 的类型 intern，
  `closure.rs::{refine_callables, refine_thunk}` 被 refine 编排直接复用。
  不能把删除整个 `unit_lower/` 当作 E3 完成标准。

对 root `unit_lower.rs` 及子树共 25 个 Rust 文件做了发现清单，包含内联测试和混合职责文件；
该物理/定义库存不是“25 个未迁模块”或完成百分比。本页只对下列见证作具体分类。

## 2. 分类 A：E3 终态迁移差距及组合缺口

本节是初审的历史快照，不是当前剩余工作表。A3 和 A4 的原始固定见证已在普通入口使用
Refine；A2 四项受限迁移已有本地候选，但尚未合入所核对的主干 `8207b212`。
详见 [E3 对账的固定见证复核](ownership-refinement-status.md#早期固定见证复核2026-11-21)，不要按本节旧路径判断当前状态。

下表保留首轮审计的路由结论，后继固定用例的状态见 §7 及 E3 对账。

| ID | 精确见证与当前行为 | 生产落点 / 分类依据 |
|---|---|---|
| A1 | `refine_tests::container_tests::map_cross_function_routing_is_isolated`：初始仅简单标量 helper 不在 refine 集合；合入 SPEC-0454 后，该 helper 也进入 refine，保留 Map/Inout sibling 隔离 | 原有界缺口已由主干 `cc83d9ec` 闭合；仅限已批准的直线标量，不代表取消全部迁移门或完成统一路由 |
| A2 | `loan_region_ssa_tests::receipts::receiver_route::neighboring_receiver_shapes_keep_existing_routes`：Boolean 结果、Borrow 参数、两次调用、非零实参四份固定源的 caller 无 refine 路由，SSA/LLVM 均成功 | `subset/named_route.rs::bounded_receiver_candidate` 只新增受限 trigger；这里指没有其他迁移原因的固定 caller，不声称这些 receiver 构造在任何上下文都不能 refine |
| A3 | `unit_lower_string_tests::lower_frontend_nullable_unit_comparison_tests::nullable_when_read_views_preserve_owned_subject_for_reuse_unit_comparison` 与 `nullable_when_consumes_inner_without_duplicate_owner_unit_comparison`：owned `Node?`、`Box<Token>?`、`Rc<Int>?` 保留 view 或唯一 take，SSA/LLVM 验证成功 | refine `subject_when` 尚不接受 nullable subject；旧 `control.rs` 分派至 `nullable_when.rs`。这是已支持 pointer-like owned nullable 的迁移，不要求新增 loan/place branch ABI |
| A4 | `refine_tests::map_condition_tests::retired_ownership_primitive_boundary_tests` 第一例：nullable `Int?` subject when 与 replace 组合自然进入兼容路径，在真实 replace span 报 UnsupportedNode | 已确认组合拒绝，不把它写成“原来已能成功的程序退化”。inline nullable when 的阶段/ABI与允许范围须先核合同；不能直接扩大为所有 nullable、删除负控或重启旧 replace 实现 |

在该历史基线上，A1 是初始差距及已落地主干的有界修复，A2–A3 是 ADR-0032 终态尚未收口的具体证据；
它们不等于已批准无限扩展 caller/控制流组合。
每个实施切片仍须独立 Spec、失败测试及现有能力/清理负控；A4 尤其需要先明确能力范围。
本轮只识别这些差距，不据总合同自动开放任何新前端事实或后端准入。

## 3. 分类 B：明确延后或本次不能自动计作 E3 欠账

| 范围 | 权威与处理 |
|---|---|
| pointer-like Borrow/Inout/field/element nullable subject 的 proof lowering | [Guide 的 Nullable 阶段交接](../guide/15-conformance-and-staging.md#nullable-的阶段交接)要求后继 nullable-place/loan branch ADR；不能用 owner-only NullableBranch 代替 |
| Elvis、safe call、`as?`、nullable function value、条件借用结果与跨 nullable 的 place-return | 同上明确延后；不因 E3 统一路径目标自动实施 |
| callable Value 参数、字段/容器存储与跨 layout join | [ADR-0034](../adr/accepted/0034-refine-closures-and-callable-views.md)首片范围外，需后续实例化合同/决定，不把已有 callable view 支持外推为全覆盖 |
| dyn/Shareable、协程、自举与未排期语义 | [Guide Phase 边界](../guide/15-conformance-and-staging.md#phase-边界)明确排除 |
| D10/E2 新 owner/borrow 产品的任意形状、任意轮次等推广 | SPEC-0341 的有界产品与 E3 路由有交接，但其全体未完成项不是本轮 E3 自动实施范围；须核各自批准切片 |

例如 `refine_subset_tests::non_nominal_box_payload_is_rejected_before_refinement`
中的 `Box<Int>` 是 frontend L0117 拒绝，不是“缺一个 refine 分支”；不可为提高迁移覆盖率放行。

## 4. 分类 C：测试专用旧路径与容易误判的名字

- `with_per_family_lowering` 是 test-only 强制路径，用来保留旧语义观察与精确拒绝负控。
  `retired_ownership_primitive_boundary_tests` 第二例钉住旧 replace 拒绝；与第一例生产自然分流必须分开。
- `refine_subset_tests::map_for_unrelated_scalar_scope_keeps_legacy_routing` 名字仍含 legacy，
  但当前正文明确 `assert!(routed)` 并验证 Map-for lowering 成功。它证明 sibling 隔离与
  已迁路径，不证明生产还有一套 Map-for；本轮不顺手改名。
- `functions_outside_the_subset_keep_the_per_family_path` 只断言路由未进入 refine，
  对返回的 lowering Result 不作成功断言；不能把其每个输入都计为旧路径成功能力。
- 有 UnsupportedNode 的 guard 可能防止已退休操作重新落入旧实现；删除 guard 不等于完成迁移。

## 5. 已实现与验收未闭合分别记账

- SPEC-0360 的 literal/Group String when 已有实际 subset/build 消费与测试；当前
  `nullable_map_consume_fixture_tests.rs` 中保留 `p41_original_source_runs_through_refinement`
  及分配/清理测试。active Spec 的历史“官方 CI 待核”和旧测试文件路径需要逐项归因核验；
  不能直接说“没有实现”，也不能把某次整个 CI 绿自动填成所有验收已完成。
- SPEC-0392 的层间审查、0341 的 Unit 管线及产品交接仍有各自边界；不合并成一个 E3 完成率。
- 0451–0453 的[34项保留边界](../archive/specs/0453-lang-codegen-remaining-leaf-and-llvm-shells-batch-retirement.md#52-34-项保留清单唯一交付清单)已获用户批准；原全部删除目标未达成，修订合同有界归档。这是尺寸/职责库存，既不穷尽上述生产差距，也不能证明迁移完整。
- 初始代码头 `89b57bb8` 的 [PR #423 CI 43554274292](https://github.com/Halckon/Koven/actions/runs/43554274292)
  已成功结束；它不消除上述有测试锁定的兼容路径，也不自动完成各历史 Spec 的逐项归因。
  本次文档追加后的检查/复用须按新 head 独立核验。完整回归与既有迁移审查以实际选择范围为准，
  旧超时、CI-only 列举及其他 PR 的绿灯不转换成未执行检查通过。

## 6. 本轮证据

代码头 `89b57bb8`；macOS AArch64，Rust 1.96.0、LLVM21，独立 Cargo target。
以下九项普通测试在默认和 `loan-observation-test-support` 下分别为
**9 passed / 0 failed / 0 ignored**，命令退出码均 0：

1. A1、A2 两项路由成功见证。
2. A3 两项 owned nullable view/take 见证。
3. A4/C 共用的 `retired_ownership_primitive_boundary_tests`。
4. `refine_and_legacy_validation_gate_matrix_tests`：合法混合路由与精确拒绝位置。
5. 分类 C 的 Map-for 名称误导例与 subset-only 负控。
6. 分类 B 的非法 Box frontend 拒绝见证。

实际命令为 `cargo test --locked -p lang-codegen --lib [--features loan-observation-test-support] --`
后附以上九项的现有完整 libtest 名字。没有运行 CI-only 故障注入、0360 新增动态计数/原生测试、
frontend 全量或完整 codegen lib；这些九项不证明无限源码空间或全部 SSA 算法已正确。

## 7. 已合主干集成后的有界更新

#423 在 `28747ded` 上普通合并已合 main `cc83d9ec`，保留两侧实现；该主干包含
#424 的直线标量及此前已合的前端修复，不包含未合 #427。A1 只按 SPEC-0454 的
直线 Boolean/整数边界闭合，A2/A3/A4 与其他终态合同不随之关闭。

集成后上列九个普通见证加
`refined_linear_and_legacy_branch_helpers_coexist_in_the_native_program`，默认/feature
各 **10 passed / 0 failed / 0 ignored**，退出 0；额外见证验证 refine main/linear
与 Compatibility branching 的实际 native 调用、完整 stdout/空 stderr。
双配置 codegen all-target Clippy 通过。未重跑完整 LLVM/feature、frontend 全量或
CI-only fault；[SPEC-0453 §4.5](../archive/specs/0453-lang-codegen-remaining-leaf-and-llvm-shells-batch-retirement.md#45-runtime-abort-的-map-result--string-职责恢复)
的 feature 基线观察期限仍不是通过，最新合并候选 CI 另验。

### A2 的 Boolean 结果本地候选

在已同步 `8207b212` 的 E3 局部候选中，只迁移原 A2 见证里「独占持有非
resource 的 `Node` 参数，仅一次零参数共享接收者调用，丢弃 `Boolean` 结果」
的形态。首次回归要求该原始 caller 进入 Refine，原实现返回空路由集合而失败。
最小实现只在原有前端 Protocol 2 观察、Refine 准入和 receipt 结果判断中接纳
`Boolean`，不新增借用或清理事实，也不重写动作生成。

`boolean_receiver_refines_and_preserves_identity_and_owner_release` 在双 Unit 布局
核对原始调用源码、有/无观察产品、真实 SSA 指令及实体身份。独立 native 入口仍调用
同一个 `run`，计数器按分配身份检查它的唯一 owner 释放一次。
其余 A2 三种写法以及相应的 Boolean 结果变体仍由原普通入口负控固定在兼容路径。
这不关闭 A2 其余兼容项，不涉及括号路由，也不代表远端或 Linux 验收。

在该轮基线，A2 的借用参数见证仍走 Compatibility。新增
`borrowed_receiver_fallback_forwards_entry_loan_without_owning_release` 保留原
`run(node: Node)` 并附一层 native 调用者，双 Unit 布局中跟踪不同函数内的
loan 身份：`run` 只把导入的共享 loan 传给方法，不建立或释放 owner；外层
调用者在返回后结束原 loan，再释放最初分配的同一个 owner。该测试同时检查
真实 SSA、LLVM 和 native 计数，不扩大 Refine 准入。

在该轮基线，A2 的同一 owner 两次共享调用仍走 Compatibility。
`two_shared_receiver_calls_release_one_owner_after_both_loans_end` 在两个 Unit 布局
分别按原始调用的源码范围跟踪两条不同 loan：第一条结束后才开始第二条，两条都
指向同一参数 owner，且第二条结束后才产生唯一 Drop。外层 native 入口只创建并
转交该 owner，实际执行按分配身份验证只释放一次，不增加 Refine 准入。

在该轮基线，A2 的单个显式标量实参也仍走 Compatibility。
`explicit_scalar_receiver_fallback_preserves_callee_argument_and_owner_release`
在双 Unit 布局证明先取得接收者共享 loan，后求出 `1` 并送入独立的标量参数槽；
方法返回该参数，调用返回后结束 loan 并释放原 owner。外层 native 包装转交
同一分配，实际只释放一次，不增加 Refine 准入。

## 临时 Int Array 循环的值返回（2026-11-30，本地）

在 `f6f3e103`，由字面量构造的临时 `Array<Int>` 循环可组合实际的 `continue`、
`break` 与返回当前元素。普通 Refine 先读取活跃元素再结束本层借用和释放同一 provider，
不会将兼容实现原本可运行的源码改义。两种 Unit 布局 SSA/LLVM、Mac 原生的值返回、跳出和耗尽，
以及换成其他返回操作数仍走 Compatibility 的
[独立对照](../../crates/lang-codegen/src/ssa/refine_subset_tests/temporary_sequential_for/literal_array_value_return.rs)
均通过；不移除兼容入口，未运行 Linux 或远端 CI。

同日续验：本地 `ccab47c5` 的直接 Array 工厂可按独立实参短借用证明处理三个位置实参，
移除先前的两参数上限；`6d3fbbef` 进一步用同一证明接入工厂结果的当前 `Int` 元素返回。
工厂短借用在迭代打开前结束；元素和 provider 在复制返回值后清理。
[工厂循环回归](../../crates/lang-codegen/src/ssa/refine_subset_tests/temporary_sequential_for/factory_array_unit_return.rs)
及上面的值返回测试分别核对两种布局的 SSA/LLVM、Mac 原生和具名实参 Compatibility 对照。

本地 `377b7db5` 的[共享接收者回归](../../crates/lang-codegen/src/ssa/loan_receipt_borrowed_tests/imported_value_argument.rs)
把同一源限定入口借用上的 `node.other(); node.touch(7)` 从 Compatibility 迁到 Refine；
两布局继续核对实际调用顺序、`own Int` 传参、函数内不主动结束继承借用及外层唯一释放。
当时相邻三次调用仍走 Compatibility；当前边界以下节为准。未运行远端 CI。

## 入口 Shared 借用转发的兼容消费者

| 结构元组 | 已证路由与剩余依赖 |
| --- | --- |
| 单 Shared 根、直线、无参／一个位置 Int | `07b1eabf` 按实际调用点独立验证，不限调用数量；`c199b822` 验证 `node.touch(next())` 的无输入普通 Int 生产者，从实际 SSA 定义到消费；两布局及 Mac 原生确认 `other/next/touch/other`。其他计算、带实参生产者并未因此放行。 |
| 两个活动 Shared 根、直线、至多一个带位置 Int 的调用点 | `20d85eb9` 验证无参，`674f60ad` 验证精确单实参点；[两根回归](../../crates/lang-codegen/src/ssa/loan_receipt_borrowed_tests/two_imported_roots.rs)区分 left/right/left 的真实入口 loan、实际 Value ABI，外层分别结束与释放。两个实参调用点、三个根、投影均不在此凭据内。 |
| 具名实参 | [单根](../../crates/lang-codegen/src/ssa/loan_receipt_borrowed_tests/imported_value_argument.rs)和[两根](../../crates/lang-codegen/src/ssa/loan_receipt_borrowed_tests/two_imported_roots.rs)都有只改为单个具名标量的原样对照：实际走 Compatibility，输出与清理不变。[额外形参控制](../../crates/lang-codegen/src/ssa/loan_receipt_tests.rs)也仍走 Compatibility。 |
| 分支、非普通实参及清理 | [提前退出](../../crates/lang-codegen/src/ssa/loan_receipt_borrowed_tests/member_argument_return.rs)另有具体子 loan 的提前／正常结束凭据；直线准入不能代替。已有拥有式 receiver 的 `1 + 0` Compatibility 对照，入口 Borrow 的对应计算只识别到准入排除，未动态复验。 |

单具名标量已有词法序号 0、形参槽 0 的类型映射，且仍可要求原来的 Value、Int、完成求值和
无实参借用条件。[Refine 发射](../../crates/lang-codegen/src/ssa/refine/build/expression/call.rs)
依词法实参序号求值，再写入实际形参槽；单实参不可能重排。但仅移除具名门禁只会迁移两个
控制，不能删除 [Compatibility receiver 发射](../../crates/lang-codegen/src/ssa/unit_lower/receiver.rs)
或通用实参发射。保留该对照及无关的无 receiver 实验审计。

`9fc0a94a` 已验证 [逆序具名双标量](../../crates/lang-codegen/src/ssa/loan_receipt_borrowed_tests/reversed_named_operands.rs)
走普通 Refine：源序 B→A，ABI 实际值 A/B，入口 loan 不换手。只让 `nextB` 自带一个
值实参会保留实际 Compatibility；已有双布局 SSA／LLVM 和 Mac 原生对照。
下一依赖不是开放新拼写，而是给带资源的实际实参证明求值／清理边界：
[`nextB(Token())` 对照](../../crates/lang-codegen/src/ssa/loan_receipt_borrowed_tests/mapped_operand_cleanup.rs)
要求确切 Token loan 在 A 之前结束、原 Token 在 A 之前释放、B 的 Int 仍传给正确槽，
并在两种布局核对。同一片仍未运行该探针，不据此退役通用发射。

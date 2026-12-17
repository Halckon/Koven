# Spec 依赖图

> **性质**：生成物（勿手改） · **状态**：current · **读取时机**：追溯 Spec 依赖拓扑时 · **唯一真源**：各 Spec 正文

由 `scripts/gen_spec_dag.py` 生成；只画拓扑结构，不含验收状态；状态见[README](README.md)。
重建时机：guide 版本启用或新增/迁移 draft Spec。
SVG 版本：[dependency-graph.svg](dependency-graph.svg)。

```mermaid
flowchart TD
ARCH(("已完成<br/>archive 843 份"))
subgraph Gactive["现行 active"]
  S0291["S0291<br/>非空只读 Map 构造与插入序共享存储"]
  S0333["S0333<br/>静态 Map 返回调用的双入口闭合"]
  S0341["S0341<br/>D10 统一 compilation-unit 检查与代码生成管线"]
  S0357["S0357<br/>String subject when 的 Unit 清理事实"]
  S0360["S0360<br/>String when 清理事实的 refinement 消费"]
  S0368["S0368<br/>可信文本扩展与 UTF-8 字节往返"]
  S0390["S0390<br/>预置 Linux CI 工具链镜像"]
  S0391["S0391<br/>Codegen 测试诊断落盘与有界失败摘要"]
  S0392["S0392<br/>编译器分层复审与前端合同修复"]
  S0567["S0567<br/>v1 双宿主验收证据首片"]
  S0655["S0655<br/>F6 lang-codegen-kernel/direct_field_disjoint 直接字段/元素不相交性与常量取反折叠双轨证明"]
  S0656["S0656<br/>F6 lang-codegen-kernel/reborrow_end_gate 借用结束优先级裁决与唯一来源等价性双轨证明"]
  S0657["S0657<br/>F6 lang-codegen-kernel/element_swap_gate 元素投影提供者、借用冲突与 ProjectedSwap 准入双轨证明"]
  S0658["S0658<br/>F6 lang-codegen-kernel/receiver_field_gate 接收者字段读取、堆字段借用预检与交换来源双轨证明"]
  S0659["S0659<br/>F6 lang-codegen-kernel/root_exchange_gate 根交换精确来源、字段交换冲突与操作数不相交双轨证明"]
  S0660["S0660<br/>F6 lang-codegen-kernel/closure_root_take_gate 闭包 RootPlaceTake 就绪优先级与共享捕获准入双轨证明"]
  S0661["S0661<br/>F6 lang-codegen-kernel/borrow_return_gate BorrowReturn 预检优先级与借用调用参数门禁双轨证明"]
  S0662["S0662<br/>F6 lang-codegen-kernel/scoped_worker_gate 作用域可调用包打包形态与 Worker 签名头准入双轨证明"]
  S0663["S0663<br/>F6 lang-codegen-kernel/runtime_drop_glue_gate LLVM 运行时析构胶水类型分类与 free 依赖双轨证明"]
  S0664["S0664<br/>F6 lang-codegen-kernel/scalar_op_contract 浮点、比较、二元与检查算术操作契约双轨证明"]
  S0665["S0665<br/>F6 lang-codegen-kernel/storage_op_contract 存储交换、元素交换与可空借用存在性契约双轨证明"]
  S0666["S0666<br/>F6 lang-codegen-kernel/text_op_contract 字符串字面量、标量转串与字符串二元视图契约双轨证明"]
  S0667["S0667<br/>F6 lang-codegen-kernel/abi_boundary_binding KovenNative 返回终结符与调用参数角色绑定双轨证明"]
  S0668["S0668<br/>F6 lang-codegen-kernel/function_header_gate 函数头、非返回约束与非空边证明封闭性门禁双轨证明"]
  S0669["S0669<br/>F6 lang-codegen-kernel/provider_lease_gate Map 游标租约校验、入口定义可用性与不动点预算双轨证明"]
  S0670["S0670<br/>F6 lang-codegen-kernel/invariant_loop_phase 不变游标循环四块拓扑与退役阶段状态机双轨证明"]
  S0671["S0671<br/>F6 lang-codegen-kernel/nested_carrier_gate 嵌套封闭载体签名、调用洁净度与三分支完备门禁双轨证明"]
  S0672["S0672<br/>F6 lang-codegen-kernel/rhs_join_gate RHS 局部所有权汇合签名、菱形拓扑与终结序列双轨证明"]
  S0673["S0673<br/>F6 lang-codegen-kernel/ownership_consume_gate 值消费错误优先级、线性跨块 live-in 支配与退出借用保留双轨证明"]
  S0674["S0674<br/>F6 lang-codegen-kernel/exclusive_loan_conflict 独占 Place 借用冲突、可空借用分支优先级与回写守卫双轨证明"]
  S0675["S0675<br/>F6 lang-codegen-kernel/closure_escape_gate 闭包逃逸写入覆写/单调性、结果类型上界与投影 Place 门禁双轨证明"]
  S0676["S0676<br/>F6 lang-codegen-kernel/integer_fits_bound 整数位宽适配无溢出边界、位运算宽度与 Int 规范宽度双轨证明"]
  S0677["S0677<br/>F6 lang-codegen-kernel/container_access_contract 顺序容器长度、元素投影独占限制与可变替换契约双轨证明"]
  S0678["S0678<br/>F6 lang-codegen-kernel/loan_mutation_contract LoanMutate/LoanReplace 互斥、SharedReborrow 字符串 Niche 与 Consume/Drop 契约双轨证明"]
  S0750["S0750<br/>正式 v1 发布回执要求双宿主版本管理证据"]
  S0805["S0805<br/>接通双宿主 Preview 归档离线验收"]
  S0894["S0894<br/>F6 codegen 内核与 v1 刷新分支语义对齐"]
  S0927["S0927<br/>NET0 socket owner、release token 与平台适配层"]
  S0935["S0935<br/>MoveOnly enum 的消费式匹配"]
  S0968["S0968<br/>非空 mapOf / mutableMapOf（S6）"]
end
subgraph Gdrafts_v043["v0.43（draft）"]
  S0292["S0292<br/>链内立即消费序列与 owned 结果"]
end
subgraph Gdrafts_v044["v0.44（draft）"]
  S0334["S0334<br/>String nullable 表示与 Map 组合 ABI 前置"]
  S0335["S0335<br/>Map Borrow 结果的 caller continuation 证明"]
  S0336["S0336<br/>Single 函数值的 owned Map 结果交付"]
  S0337["S0337<br/>Single Map 条件结果与重绑 owner 运输"]
  S0338["S0338<br/>Never 条件的普通求值与 provider 不获取"]
  S0339["S0339<br/>Unit 值实参与待决调用求值"]
  S0340["S0340<br/>名义类型 nullable retest view 的普通读取"]
end
S0567 --> S0805
S0655 --> S0656
S0656 --> S0657
S0657 --> S0658
S0658 --> S0659
S0659 --> S0660
S0660 --> S0661
S0661 --> S0662
S0662 --> S0663
S0663 --> S0664
S0664 --> S0665
S0665 --> S0666
S0666 --> S0667
S0667 --> S0668
S0668 --> S0669
S0669 --> S0670
S0670 --> S0671
S0671 --> S0672
S0672 --> S0673
S0673 --> S0674
S0674 --> S0675
S0675 --> S0676
S0676 --> S0677
S0677 --> S0678
ARCH --> S0292
ARCH --> S0333
ARCH --> S0334
ARCH --> S0335
ARCH --> S0336
ARCH --> S0337
ARCH --> S0338
ARCH --> S0339
ARCH --> S0340
ARCH --> S0341
ARCH --> S0655
ARCH --> S0750
ARCH --> S0805
```

## 节点链接

| 节点 | 分区 | 文档 |
|---|---|---|
| SPEC-0291 | active | [0291-readonly-map-construction.md](active/0291-readonly-map-construction.md) |
| SPEC-0333 | active | [0333-static-map-callers.md](active/0333-static-map-callers.md) |
| SPEC-0341 | active | [0341-shared-lowering-core.md](active/0341-shared-lowering-core.md) |
| SPEC-0357 | active | [0357-string-when-ownership-facts.md](active/0357-string-when-ownership-facts.md) |
| SPEC-0360 | active | [0360-string-when-refinement.md](active/0360-string-when-refinement.md) |
| SPEC-0368 | active | [0368-text-byte-foundation.md](active/0368-text-byte-foundation.md) |
| SPEC-0390 | active | [0390-prebuilt-ci-toolchain.md](active/0390-prebuilt-ci-toolchain.md) |
| SPEC-0391 | active | [0391-codegen-test-diagnostics.md](active/0391-codegen-test-diagnostics.md) |
| SPEC-0392 | active | [0392-compiler-layered-review.md](active/0392-compiler-layered-review.md) |
| SPEC-0567 | active | [0567-v1-release-evidence.md](active/0567-v1-release-evidence.md) |
| SPEC-0655 | active | [0655-f6-codegen-direct-field-disjoint-machine-proof.md](active/0655-f6-codegen-direct-field-disjoint-machine-proof.md) |
| SPEC-0656 | active | [0656-f6-codegen-reborrow-end-gate-machine-proof.md](active/0656-f6-codegen-reborrow-end-gate-machine-proof.md) |
| SPEC-0657 | active | [0657-f6-codegen-element-swap-gate-machine-proof.md](active/0657-f6-codegen-element-swap-gate-machine-proof.md) |
| SPEC-0658 | active | [0658-f6-codegen-receiver-field-gate-machine-proof.md](active/0658-f6-codegen-receiver-field-gate-machine-proof.md) |
| SPEC-0659 | active | [0659-f6-codegen-root-exchange-gate-machine-proof.md](active/0659-f6-codegen-root-exchange-gate-machine-proof.md) |
| SPEC-0660 | active | [0660-f6-codegen-closure-root-take-machine-proof.md](active/0660-f6-codegen-closure-root-take-machine-proof.md) |
| SPEC-0661 | active | [0661-f6-codegen-borrow-return-gate-machine-proof.md](active/0661-f6-codegen-borrow-return-gate-machine-proof.md) |
| SPEC-0662 | active | [0662-f6-codegen-scoped-worker-gate-machine-proof.md](active/0662-f6-codegen-scoped-worker-gate-machine-proof.md) |
| SPEC-0663 | active | [0663-f6-codegen-runtime-drop-glue-machine-proof.md](active/0663-f6-codegen-runtime-drop-glue-machine-proof.md) |
| SPEC-0664 | active | [0664-f6-codegen-scalar-op-contract-machine-proof.md](active/0664-f6-codegen-scalar-op-contract-machine-proof.md) |
| SPEC-0665 | active | [0665-f6-codegen-storage-op-contract-machine-proof.md](active/0665-f6-codegen-storage-op-contract-machine-proof.md) |
| SPEC-0666 | active | [0666-f6-codegen-text-op-contract-machine-proof.md](active/0666-f6-codegen-text-op-contract-machine-proof.md) |
| SPEC-0667 | active | [0667-f6-codegen-abi-boundary-binding-machine-proof.md](active/0667-f6-codegen-abi-boundary-binding-machine-proof.md) |
| SPEC-0668 | active | [0668-f6-codegen-function-header-gate-machine-proof.md](active/0668-f6-codegen-function-header-gate-machine-proof.md) |
| SPEC-0669 | active | [0669-f6-codegen-provider-lease-gate-machine-proof.md](active/0669-f6-codegen-provider-lease-gate-machine-proof.md) |
| SPEC-0670 | active | [0670-f6-codegen-invariant-loop-phase-machine-proof.md](active/0670-f6-codegen-invariant-loop-phase-machine-proof.md) |
| SPEC-0671 | active | [0671-f6-codegen-nested-carrier-gate-machine-proof.md](active/0671-f6-codegen-nested-carrier-gate-machine-proof.md) |
| SPEC-0672 | active | [0672-f6-codegen-rhs-join-gate-machine-proof.md](active/0672-f6-codegen-rhs-join-gate-machine-proof.md) |
| SPEC-0673 | active | [0673-f6-codegen-ownership-consume-gate-machine-proof.md](active/0673-f6-codegen-ownership-consume-gate-machine-proof.md) |
| SPEC-0674 | active | [0674-f6-codegen-exclusive-loan-conflict-machine-proof.md](active/0674-f6-codegen-exclusive-loan-conflict-machine-proof.md) |
| SPEC-0675 | active | [0675-f6-codegen-closure-escape-gate-machine-proof.md](active/0675-f6-codegen-closure-escape-gate-machine-proof.md) |
| SPEC-0676 | active | [0676-f6-codegen-integer-fits-bound-machine-proof.md](active/0676-f6-codegen-integer-fits-bound-machine-proof.md) |
| SPEC-0677 | active | [0677-f6-codegen-container-access-contract-machine-proof.md](active/0677-f6-codegen-container-access-contract-machine-proof.md) |
| SPEC-0678 | active | [0678-f6-codegen-loan-mutation-contract-machine-proof.md](active/0678-f6-codegen-loan-mutation-contract-machine-proof.md) |
| SPEC-0750 | active | [0750-formal-release-lifecycle-gate.md](active/0750-formal-release-lifecycle-gate.md) |
| SPEC-0805 | active | [0805-preview-offline-verification.md](active/0805-preview-offline-verification.md) |
| SPEC-0894 | active | [0894-f6-codegen-kernel-refresh-alignment.md](active/0894-f6-codegen-kernel-refresh-alignment.md) |
| SPEC-0927 | active | [0927-net0-socket-owner-adapter.md](active/0927-net0-socket-owner-adapter.md) |
| SPEC-0935 | active | [0935-enum-payload-consume.md](active/0935-enum-payload-consume.md) |
| SPEC-0968 | active | [0968-non-empty-map-of.md](active/0968-non-empty-map-of.md) |
| SPEC-0292 | drafts/v0.43 | [0292-immediate-consuming-sequence.md](drafts/v0.43/0292-immediate-consuming-sequence.md) |
| SPEC-0334 | drafts/v0.44 | [0334-nullable-string-map-abi.md](drafts/v0.44/0334-nullable-string-map-abi.md) |
| SPEC-0335 | drafts/v0.44 | [0335-map-borrow-caller-proof.md](drafts/v0.44/0335-map-borrow-caller-proof.md) |
| SPEC-0336 | drafts/v0.44 | [0336-single-map-callable-results.md](drafts/v0.44/0336-single-map-callable-results.md) |
| SPEC-0337 | drafts/v0.44 | [0337-single-map-conditional-owner.md](drafts/v0.44/0337-single-map-conditional-owner.md) |
| SPEC-0338 | drafts/v0.44 | [0338-never-condition-evaluation.md](drafts/v0.44/0338-never-condition-evaluation.md) |
| SPEC-0339 | drafts/v0.44 | [0339-unit-call-argument-values.md](drafts/v0.44/0339-unit-call-argument-values.md) |
| SPEC-0340 | drafts/v0.44 | [0340-nullable-nominal-retest-view.md](drafts/v0.44/0340-nullable-nominal-retest-view.md) |
| 已完成 Spec（843 份） | archive | [archive/specs/README.md](../archive/specs/README.md) |

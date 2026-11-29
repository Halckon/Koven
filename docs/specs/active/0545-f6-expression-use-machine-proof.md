# SPEC-0545：F6 第四十三片 `type_checking/expression_use` 表达式语境与 `inout` 存储解包双轨证明

> **性质**：交付合同 · **状态**：in-progress · **读取时机**：实施或验收 F6 第四十三片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 2 / Type Checking 形式化验证 F6 第四十三片 |
| 前置 Spec | [SPEC-0544](0544-f6-loan-conflict-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

将 `crates/lang-frontend/src/type_checking/expression_use.rs` 中的语句容器尾表达式值语境判断、元素语句位索引判定、语句语境传播分派、`inout` 存储括号解包步进与控制流分支尾动作抽离至零分配共享纯内核 `crates/lang-frontend/src/type_checking/expression_use_kernel.rs`（`tail_is_value_context`、`is_statement_position_element`、`inout_storage_step`、`statement_propagation_kind`、`control_tail_action`），由生产代码与 Kani harness 直接共享，补齐双轨机器证明（累计至 43 片 / 264 条 Lean 4 定理 / 122 个 Kani harness）。不改变任何类型检查语义或公开 Rust API。

### 1.1 证明对象与源码对应

共 6 条 Lean 4 定理（3 条 `unbounded` + 3 条 `complete finite domain`）：

1. **`statementPosition_block_all_elements`（`unbounded`）**：对任意自然数 `index, len : Nat`，`Block` 容器内元素处于语句位当且仅当 `index < len`。
2. **`statementPosition_valueTail_excludes_last`（`unbounded`）**：对任意 `LambdaBody` / `ControlBody` 与任意自然数 `index, len : Nat`，元素处于语句位当且仅当 `index + 1 < len`（精确排除尾表达式）。
3. **`inoutChain_group_prefix_invariant`（`unbounded`）**：对任意长度括号链 `chain : List ExprShape`，前缀追加 `Group` 仅将最终标记目标下标平移 `+1`。
4. **`inoutStorageStep_exact_partition`（`complete finite domain`）**：`inoutStorageStep` 仅对 `Group` 解包、仅对 `Name` 标记 `InoutStorage`，其余一律停止。
5. **`statementPropagation_exact_partition`（`complete finite domain`）**：`statementPropagationKind` 仅对 `Group` / `If` / `When` 向下传播，对 `Name` / `Other` 终止为 `Leaf`。
6. **`controlTailAction_exact`（`complete finite domain`）**：`controlTailAction` 精确区分直接表达式、非空 `ControlBody` 检查尾元素与空/其他语句停止。

### 1.2 Kani 有界验证（生产共享内核）

在 `crates/lang-frontend/src/type_checking/expression_use_kernel_kani.rs` 中提供 3 个零堆分配 harness：

- `verify_statement_position_element_full_usize_domain`：全 64 位 `usize` 符号域验证 `tail_is_value_context` 与 `is_statement_position_element` 无溢出且与独立参考实现完全一致。
- `verify_expression_shape_and_control_tail_partition_exhaustive`：穷举全部 `ExpressionNodeShape`、`ControlTailKind` 与 `has_last` 验证传播与控制尾动作划分。
- `verify_inout_storage_chain_group_peeling_len_6`：在长度 `<= 6` 的任意符号表达式链上验证生产 `inout_storage_step` 解包循环与独立首非-Group 查找等价。

## 2. 证据账本

### 2.1 Lean 4 公理审计（`#print axioms` 实测）

```text
'F6ExpressionUse.statementPosition_block_all_elements' depends on axioms: [propext]
'F6ExpressionUse.statementPosition_valueTail_excludes_last' depends on axioms: [propext]
'F6ExpressionUse.inoutChain_group_prefix_invariant' does not depend on any axioms
'F6ExpressionUse.inoutStorageStep_exact_partition' depends on axioms: [propext]
'F6ExpressionUse.statementPropagation_exact_partition' depends on axioms: [propext]
'F6ExpressionUse.controlTailAction_exact' depends on axioms: [propext]
```

### 2.2 诚实边界声明

本片证明覆盖 `expression_use_kernel.rs` 的纯规则内核与对应 Lean 4 抽象模型（其中 3 条为无界自然数/列表定理，3 条为完整有限域定理），以及 Kani 在生产 Rust 代码上的有界/全标量符号验证；不声称对整棵 AST 分配或完整 Phase 2 类型检查器的端到端 G4 证明。

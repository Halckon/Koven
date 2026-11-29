# SPEC-0549：F6 第四十七片 `type_checking/flow_effects`（`when_prefix` 与 `syntactic_jumps`）前缀扫描与语法必停双轨证明

> **性质**：交付合同 · **状态**：in-progress · **读取时机**：实施或验收 F6 第四十七片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 2 / Type Checking 形式化验证 F6 第四十七片 |
| 前置 Spec | [SPEC-0548](0548-f6-nullable-when-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

将 `crates/lang-frontend/src/type_checking/flow_effects/when_prefix.rs` 与 `crates/lang-frontend/src/type_checking/flow_effects/syntactic_jumps.rs` 中的 `when` 条件结果选取与单步前缀状态转移（`when_condition_outcome`、`when_condition_step`）、`if` / `when` / 节点序列的语法必停规则（`if_stops`、`when_stops`、`sequence_stops_by`）以及调用表达式 callee 无条件求值范围分类（`call_callee_eval_scope`）抽离至零分配共享纯内核 `crates/lang-frontend/src/type_checking/flow_effects/when_prefix_jumps_kernel.rs`，由生产代码与 Kani harness 直接共享，补齐双轨机器证明（累计至 47 片 / 288 条 Lean 4 定理 / 134 个 Kani harness）。不改变任何流敏感分析语义或公开 Rust API。

### 1.1 证明对象与源码对应

共 6 条 Lean 4 定理（3 条 `unbounded` + 3 条 `complete finite domain`）：

1. **`sequenceStops_iff_exists_true`（`unbounded`）**：对任意长度 `xs : List Bool`，`sequenceStops xs = true` 当且仅当存在子节点必停。
2. **`sequenceStops_append`（`unbounded`）**：对任意两段节点序列 `xs, ys : List Bool`，`sequenceStops (xs ++ ys) = sequenceStops xs || sequenceStops ys`。
3. **`runWhenConditions_mayMatch_monotone`（`unbounded`）**：对任意长度条件列表，`runWhenConditions` 保持 `mayMatch` 单调递增（一旦命中永不回退）。
4. **`whenConditionStep_exact`（`complete finite domain`）**：精确刻画操作数必停（保留 `mayMatch` 并终止）与正常条件（更新 `mayMatch || yes` 并在 `!no` 时终止）。
5. **`ifStops_and_whenStops_soundness`（`complete finite domain`）**：无 `else` 的 `if` 与可漏过所有分支的 `when` 均仅在条件/subject 必停时才必停。
6. **`callCalleeEvalScope_safe_excludes_args`（`complete finite domain`）**：安全成员调用 `?.` 仅无条件求值 receiver，绝不无条件求值实参（与 `gate?.cond(break)` 语义一致）。

### 1.2 Kani 有界验证（生产共享内核）

在 `crates/lang-frontend/src/type_checking/flow_effects/when_prefix_jumps_kernel_kani.rs` 中提供 3 个零堆分配 harness：

- `verify_when_condition_step_and_prefix_monotonicity_len_6`：在长度 `<= 6` 的任意条件序列上验证 `when_condition_outcome`、`when_condition_step` 与 `may_match` 单调性及早停条件。
- `verify_if_when_and_call_callee_stop_rules_exhaustive`：穷举 `if_stops`、`when_stops` 与 `call_callee_eval_scope` 的安全不变量。
- `verify_sequence_stops_homomorphism_len_6`：在总长度 `<= 6` 的任意切片拼接上验证 `sequence_stops_by` 同态律与参考实现一致性。

## 2. 证据账本

### 2.1 Lean 4 公理审计（`#print axioms` 实测）

```text
'F6WhenPrefixJumps.sequenceStops_iff_exists_true' depends on axioms: [propext]
'F6WhenPrefixJumps.sequenceStops_append' depends on axioms: [propext]
'F6WhenPrefixJumps.runWhenConditions_mayMatch_monotone' depends on axioms: [propext]
'F6WhenPrefixJumps.whenConditionStep_exact' does not depend on any axioms
'F6WhenPrefixJumps.ifStops_and_whenStops_soundness' does not depend on any axioms
'F6WhenPrefixJumps.callCalleeEvalScope_safe_excludes_args' depends on axioms: [propext]
```

### 2.2 诚实边界声明

本片证明覆盖 `when_prefix_jumps_kernel.rs` 的纯规则内核与对应 Lean 4 抽象模型（其中 3 条为无界列表定理，3 条为完整有限域定理），以及 Kani 在生产 Rust 代码上的有界/全有限域符号验证；不声称对完整 `SyntacticJumps` 图遍历或 Phase 2 类型检查器的端到端 G4 证明。

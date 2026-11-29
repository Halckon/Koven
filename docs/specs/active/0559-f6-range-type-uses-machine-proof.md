# SPEC-0559：F6 第五十七片 `type_checking/range_type_uses` N1a 使用位置门禁与短路求值双轨证明

> **性质**：交付合同 · **状态**：in-progress · **读取时机**：实施或验收 F6 第五十七片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Type Checking / Range Type Uses 形式化验证 F6 第五十七片 |
| 前置 Spec | [SPEC-0558](0558-f6-display-completion-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

将 `crates/lang-frontend/src/type_checking/range_type_uses.rs` 中的 4 类 N1a range carrier 使用位置门禁（参数模式禁用、局部变量 `borrow val` 要求、常量声明禁用、显式返回缺失 `from` 来源）抽离至零分配共享纯内核 `crates/lang-frontend/src/type_checking/range_type_uses_kernel.rs`，并将 O(1) 语法模式检查前置以在 `borrow` 参数和已有 `result_source` 场景下跳过类型遍历，由生产代码与 Kani harness 直接共享（累计 **57 片 / 348 条 Lean 4 定理 / 164 个 Kani harness**）。不改变任何诊断行为或公开 Rust API。

### 1.1 证明对象与源码对应

共 6 条 Lean 4 定理（全部 6 条为 `complete finite domain`）：

1. **`rangeParam_borrow_always_allowed`（`complete finite domain`）**：隐式或显式 `borrow` 参数恒被允许。
2. **`rangeParam_own_inout_exact`（`complete finite domain`）**：参数被拒当且仅当模式为 `own`/`inout` 且类型含 range carrier。
3. **`rangeLocal_borrowVal_always_allowed`（`complete finite domain`）**：`borrow val` 局部变量恒不触发局部逃逸错误。
4. **`rangeLocal_nonBorrowVal_exact`（`complete finite domain`）**：非 `borrow val` 局部变量被拒当且仅当显式标注或初值含 range carrier。
5. **`rangeConstant_comm_and_exact`（`complete finite domain`）**：常量禁用门对称且精确等价于标注或初值含 range carrier。
6. **`rangeExplicitResult_missingSource_exact`（`complete finite domain`）**：显式函数返回缺失 `from` 来源当且仅当无 `result_source` 且返回类型含 range carrier。

### 1.2 Kani 有界验证与单元测试覆盖

- **Kani（`range_type_uses_kernel_kani.rs`，3 个零堆分配 harness）**：
  - `verify_range_param_mode_forbidden_and_short_circuit_exhaustive`：全 `Option<ParameterModeMarker> × Bool` 域验证精确性与短路回调。
  - `verify_range_local_and_constant_gates_short_circuit_exhaustive`：全 `VariableKind × Bool × Bool` 域验证局部变量与常量门禁及短路回调。
  - `verify_range_explicit_result_missing_source_short_circuit_exhaustive`：全 `Bool × Bool` 域验证显式返回来源门禁与短路回调。
- **Rust 单元测试（`range_type_uses_kernel_tests.rs`）**：以 `panic!` 回调断言门禁短路时不触发昂贵的类型/表达式查询。

## 2. 证据账本

### 2.1 Lean 4 公理审计（`#print axioms` 实测）

```text
'F6RangeTypeUses.rangeParam_borrow_always_allowed' depends on axioms: [propext]
'F6RangeTypeUses.rangeParam_own_inout_exact' depends on axioms: [propext]
'F6RangeTypeUses.rangeLocal_borrowVal_always_allowed' does not depend on any axioms
'F6RangeTypeUses.rangeLocal_nonBorrowVal_exact' depends on axioms: [propext]
'F6RangeTypeUses.rangeConstant_comm_and_exact' depends on axioms: [propext]
'F6RangeTypeUses.rangeExplicitResult_missingSource_exact' depends on axioms: [propext]
```

### 2.2 诚实边界声明

本片证明覆盖 `range_type_uses_kernel.rs` 的 4 道纯门禁内核（Lean 4 证明有限域布尔/枚举模型，Kani 在生产 Rust 代码上穷举验证精确性与短路调用次数）；不声称对 `file_contains_range`/`unit_contains_range` 图遍历或 `SyntaxAst` 整树收集的端到端 G4 证明。

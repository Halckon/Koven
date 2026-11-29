# SPEC-0560：F6 第五十八片 `analysis/unit_recovery` 与 `unit_basic_ownership` 恢复分流及短路门禁双轨证明

> **性质**：交付合同 · **状态**：in-progress · **读取时机**：实施或验收 F6 第五十八片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Analysis / Unit Recovery 形式化验证 F6 第五十八片 |
| 前置 Spec | [SPEC-0559](0559-f6-range-type-uses-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

将 `crates/lang-frontend/src/analysis/unit_recovery.rs` 的恢复期隐式 Display 补全门禁与重查选择，以及 `crates/lang-frontend/src/analysis/unit_basic_ownership.rs` 的基础能力验证分流，抽离至零分配共享纯内核 `crates/lang-frontend/src/analysis/unit_recovery_kernel.rs`，严格保留短路求值与错误传播顺序，由生产代码与 Kani harness 直接共享（累计 **58 片 / 354 条 Lean 4 定理 / 167 个 Kani harness**）。不改变任何分析行为或公开 Rust API。

### 1.1 证明对象与源码对应

共 6 条 Lean 4 定理（全部 6 条为 `complete finite domain`）：

1. **`recovery_invalidBasic_skips_completion`（`complete finite domain`）**：基础类型无效时，恢复编排恒保留初始产物，与补全/重查结果无关。
2. **`recovery_completionErr_propagates`（`complete finite domain`）**：基础类型有效且补全返回内部错误时，恒传播类型内部错误。
3. **`recovery_completionNone_keeps_initial`（`complete finite domain`）**：基础类型有效且补全返回 `none` 时，恒保留初始产物。
4. **`recovery_completionSome_follows_recheck`（`complete finite domain`）**：基础类型有效且补全返回 `some` 时，结果精确由重查决定。
5. **`basicDispatch_notBasic_skips_ownership`（`complete finite domain`）**：`NotBasic` 分流恒跳过所有权检查，直接返回 `.notBasic`。
6. **`basicDispatch_basic_exact`（`complete finite domain`）**：基础类型通过时，分流结果精确等价于所有权检查成功或失败。

### 1.2 Kani 有界验证与单元测试覆盖

- **Kani（`unit_recovery_kernel_kani.rs`，3 个零堆分配 harness）**：
  - `verify_run_recovery_display_completion_short_circuit_exhaustive`：全状态域验证补全门禁与短路回调。
  - `verify_select_recovery_stage_short_circuit_exhaustive`：全状态域验证补全产物选择、重查短路与错误传播。
  - `verify_dispatch_basic_ownership_short_circuit_exhaustive`：全状态域验证 `NotBasic` 短路与 `Ok`/`Err` 分流。
- **Rust 单元测试（`unit_recovery_kernel_tests.rs`）**：以 `panic!` 回调断言短路分支绝不调用下游补全或所有权检查。

## 2. 证据账本

### 2.1 Lean 4 公理审计（`#print axioms` 实测）

```text
'F6UnitRecovery.recovery_invalidBasic_skips_completion' does not depend on any axioms
'F6UnitRecovery.recovery_completionErr_propagates' does not depend on any axioms
'F6UnitRecovery.recovery_completionNone_keeps_initial' does not depend on any axioms
'F6UnitRecovery.recovery_completionSome_follows_recheck' depends on axioms: [propext]
'F6UnitRecovery.basicDispatch_notBasic_skips_ownership' does not depend on any axioms
'F6UnitRecovery.basicDispatch_basic_exact' depends on axioms: [propext]
```

### 2.2 诚实边界声明

本片证明覆盖 `unit_recovery_kernel.rs` 的 3 个纯分流控制内核（Lean 4 证明有限域状态转换模型，Kani 在生产 Rust 代码上穷举验证精确性、返回值与短路调用次数）；不声称对 `check_compilation_unit_types_recovering` 或 `check_compilation_unit_ownership_recovering` 整管线的端到端 G4 证明。

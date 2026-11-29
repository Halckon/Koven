# SPEC-0550：F6 第四十八片 `type_checking/result_source` 与 `declaration_frontier` 载体来源准入与声明前沿双轨证明

> **性质**：交付合同 · **状态**：in-progress · **读取时机**：实施或验收 F6 第四十八片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 2 / Type Checking 形式化验证 F6 第四十八片 |
| 前置 Spec | [SPEC-0549](0549-f6-when-prefix-jumps-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

将 `crates/lang-frontend/src/type_checking/result_source.rs`（`resolve_result_source`、`carrier_shape_issue`）与 `crates/lang-frontend/src/type_checking/declaration_frontier.rs`（`unsupported_declaration`）中的 carrier receiver/参数模式准入、元素类型形态一致性检查与声明前沿语义门优先级分类抽离至零分配共享纯内核 `crates/lang-frontend/src/type_checking/result_source_kernel.rs`（`carrier_receiver_allowed`、`carrier_param_mode_allowed`、`carrier_shape_valid`、`classify_declaration_frontier`），由生产代码与 Kani harness 直接共享，补齐双轨机器证明（累计至 48 片 / 294 条 Lean 4 定理 / 137 个 Kani harness）。不改变任何类型检查语义、诊断文案或公开 Rust API。

### 1.1 证明对象与源码对应

共 6 条 Lean 4 定理（2 条 `unbounded` + 4 条 `complete finite domain`）：

1. **`carrierShapeValid_exact`（`unbounded`）**：对任意 `res, src : Option Nat`，`carrierShapeValid` 为真当且仅当非 carrier，或两者皆为 `some t` 且相等。
2. **`carrierShapeValid_symmetric`（`unbounded`）**：对任意 `res, src : Option Nat`，`carrierShapeValid` 关于结果与来源对称。
3. **`carrierReceiverAllowed_exact`（`complete finite domain`）**：`carrierReceiverAllowed` 精确允许且仅允许 `some .borrow`。
4. **`carrierParamModeAllowed_exact`（`complete finite domain`）**：`carrierParamModeAllowed` 精确允许 `defaultOrBorrow` 并拒绝 `ownOrInout`。
5. **`declarationFrontier_precedence`（`complete finite domain`）**：非函数声明恒放行，函数声明中扩展接收者拒绝严格优先于未授权 carrier producer 拒绝。
6. **`declarationFrontier_authorization_monotone`（`complete finite domain`）**：授予 producer 权限对声明前沿分类单调，永不新增拒绝。

### 1.2 Kani 有界验证（生产共享内核）

在 `crates/lang-frontend/src/type_checking/result_source_kernel_kani.rs` 中提供 3 个零堆分配 harness：

- `verify_carrier_receiver_and_param_mode_exhaustive`：穷举 `Option<ParameterMode>` 与 `CarrierParamModeKind` 验证准入规则。
- `verify_carrier_shape_valid_full_u32_domain`：在全 32 位 `Option<u32> × Option<u32>` 符号域上验证 `carrier_shape_valid` 精确合同与对称性。
- `verify_declaration_frontier_precedence_and_monotonicity_exhaustive`：穷举全部 `bool^4` 组合验证声明前沿优先级与授权单调性。

## 2. 证据账本

### 2.1 Lean 4 公理审计（`#print axioms` 实测）

```text
'F6ResultSource.carrierShapeValid_exact' depends on axioms: [propext, Quot.sound]
'F6ResultSource.carrierShapeValid_symmetric' depends on axioms: [propext]
'F6ResultSource.carrierReceiverAllowed_exact' depends on axioms: [propext]
'F6ResultSource.carrierParamModeAllowed_exact' depends on axioms: [propext]
'F6ResultSource.declarationFrontier_precedence' does not depend on any axioms
'F6ResultSource.declarationFrontier_authorization_monotone' does not depend on any axioms
```

### 2.2 诚实边界声明

本片证明覆盖 `result_source_kernel.rs` 的纯规则内核与对应 Lean 4 抽象模型（其中 2 条为无界自然数选项定理，4 条为完整有限域定理），以及 Kani 在生产 Rust 代码上的全标量/有限域符号验证；不声称对完整 AST 名称查找或 Phase 2 类型检查器的端到端 G4 证明。

# SPEC-0565：F6 第六十三片 `type_checking/map_iteration` 与 `map_iteration_validation` 构造器双射、来源一致性及分量校验双轨证明

> **性质**：交付合同 · **状态**：in-progress · **读取时机**：实施或验收 F6 第六十三片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Type Checking & Ownership / Map Iteration 形式化验证 F6 第六十三片 |
| 前置 Spec | [SPEC-0564](0564-f6-constant-evaluation-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

将 `crates/lang-frontend/src/type_checking/map_iteration.rs` 的 `MapIterationKind ↔ IntrinsicTypeConstructor` 局部双射，以及 `crates/lang-frontend/src/ownership_checking/compilation_unit/map_iteration_validation.rs` 的来源访问一致性与分量校验短路门抽离至零分配共享纯内核 `crates/lang-frontend/src/type_checking/map_iteration_kernel.rs`，由生产代码与 Kani harness 直接共享（累计 **63 片 / 384 条 Lean 4 定理 / 182 个 Kani harness**）。不改变任何 Map 迭代校验行为或公开 Rust API。

### 1.1 证明对象与源码对应

共 6 条 Lean 4 定理（全部 6 条为 `complete finite domain`）：

1. **`fromConstructor_toConstructor_roundtrip`（`complete finite domain`）**：`fromConstructor (toConstructor k) = some k`。
2. **`toConstructor_fromConstructor_roundtrip`（`complete finite domain`）**：若 `fromConstructor c = some k`，则 `toConstructor k = c`。
3. **`fromConstructor_nonMap_none`（`complete finite domain`）**：非 `map`/`mutableMap` 构造器一律返回 `none`。
4. **`sourceAccessConsistent_iff_eq`（`complete finite domain`）**：来源访问一致性精确等价于布尔相等。
5. **`componentEntryValid_exact`（`complete finite domain`）**：分量校验门为真当且仅当四项条件全部成立。
6. **`componentEntryValid_nonShared_false`（`complete finite domain`）**：非 `Shared` 绑定恒被分量校验门拒绝。

### 1.2 Kani 有界验证与单元测试覆盖

- **Kani（`map_iteration_kernel_kani.rs`，3 个零堆分配 harness）**：
  - `verify_map_iteration_constructor_bijection_exhaustive`：全 8 种 `IntrinsicTypeConstructor` 与 2 种 `MapIterationKind` 域穷举验证局部双射。
  - `verify_map_iteration_source_access_consistent_exhaustive`：全布尔域验证来源访问一致性。
  - `verify_map_iteration_component_entry_valid_short_circuit_exhaustive`：全布尔域验证四项分量校验精确性与三级短路回调。
- **Rust 单元测试（`map_iteration_kernel_tests.rs`）**：验证双射、非 Map 构造器拒绝以及 `panic!` 回调短路断言。

## 2. 证据账本

### 2.1 Lean 4 公理审计（`#print axioms` 实测）

```text
'F6MapIteration.fromConstructor_toConstructor_roundtrip' does not depend on any axioms
'F6MapIteration.toConstructor_fromConstructor_roundtrip' depends on axioms: [propext]
'F6MapIteration.fromConstructor_nonMap_none' depends on axioms: [propext]
'F6MapIteration.sourceAccessConsistent_iff_eq' depends on axioms: [propext]
'F6MapIteration.componentEntryValid_exact' depends on axioms: [propext]
'F6MapIteration.componentEntryValid_nonShared_false' does not depend on any axioms
```

### 2.2 诚实边界声明

本片证明覆盖 `map_iteration_kernel.rs` 的纯双射与短路门禁内核（Lean 4 证明有限域模型，Kani 在生产 Rust 代码上穷举验证）；`map_iteration_validation.rs` 的有序表扫描与集合包含查询由既有 Rust 测试覆盖，不声称容器扫描端到端 G4 证明。

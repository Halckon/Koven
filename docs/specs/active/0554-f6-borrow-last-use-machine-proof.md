# SPEC-0554：F6 第五十二片 `ownership_checking/borrow_last_use` 借用存活闭包、死绑定划分与直线表达式过滤双轨证明

> **性质**：交付合同 · **状态**：in-progress · **读取时机**：实施或验收 F6 第五十二片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 3 / Ownership Checking 形式化验证 F6 第五十二片 |
| 前置 Spec | [SPEC-0553](0553-f6-loop-no-carry-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

将 `crates/lang-frontend/src/ownership_checking/borrow_last_use.rs` 中直线借用存活分析的初始种子判定、父链扩展防重门、死绑定互斥划分、短路二元运算符排斥与命名范围循环记录门抽离至零分配共享纯内核 `crates/lang-frontend/src/ownership_checking/borrow_last_use_kernel.rs`，由生产代码与 Kani harness 直接共享（累计 **52 片 / 318 条 Lean 4 定理 / 149 个 Kani harness**）。不改变任何借用存活行为或公开 Rust API。

### 1.1 证明对象与源码对应

共 6 条 Lean 4 定理（2 条 `unbounded` + 4 条 `complete finite domain`）：

1. **`seedIsLive_exact`（`complete finite domain`）**：初始存活种子必须属于 `active` 且至少出现在 `future` 或 `inherited`。
2. **`dead_and_live_partition_active`（`complete finite domain`）**：`isDeadAfterClosure` 与存活标记在 `active` 集合上构成精确互斥划分。
3. **`shouldPropagateParentLive_exact`（`complete finite domain`）**：父绑定扩展门精确防止重复入队并保持 `active` 封闭性。
4. **`supportedBinaryOp_excludes_shortCircuit`（`complete finite domain`）**：直线表达式分析严格排斥 `&&`、`||`、`?:` 三类短路/条件二元运算符。
5. **`recordAfterStatement_none_always_true`（`unbounded`）**：无命名范围循环时，对任意 `stmt : Nat` 均记录未来使用集合。
6. **`recordAfterStatement_some_iff_eq`（`unbounded`）**：存在命名范围循环时，仅在精确匹配 `lastRead : Nat` 时记录。

### 1.2 Kani 有界验证（生产共享内核）

在 `crates/lang-frontend/src/ownership_checking/borrow_last_use_kernel_kani.rs` 中提供 3 个零堆分配 harness：

- `verify_borrow_liveness_seed_propagation_and_dead_partition_exhaustive`：全布尔域验证种子判定、父链扩展与死/活互斥划分。
- `verify_straight_line_binary_op_excludes_short_circuit_exhaustive`：在全部 25 种 `BinaryOperator` 枚举上穷举验证仅排斥 `LogicalAnd`/`LogicalOr`/`Elvis`。
- `verify_should_record_after_statement_full_u32_domain`：在全 32 位符号语句编号域上验证记录门精确性。

## 2. 证据账本

### 2.1 Lean 4 公理审计（`#print axioms` 实测）

```text
'F6BorrowLastUse.seedIsLive_exact' depends on axioms: [propext]
'F6BorrowLastUse.dead_and_live_partition_active' depends on axioms: [propext]
'F6BorrowLastUse.shouldPropagateParentLive_exact' depends on axioms: [propext]
'F6BorrowLastUse.supportedBinaryOp_excludes_shortCircuit' depends on axioms: [propext]
'F6BorrowLastUse.recordAfterStatement_none_always_true' does not depend on any axioms
'F6BorrowLastUse.recordAfterStatement_some_iff_eq' depends on axioms: [propext, Quot.sound]
```

### 2.2 诚实边界声明

本片证明覆盖 `borrow_last_use_kernel.rs` 的纯规则内核与对应 Lean 4 抽象模型（2 条无界自然数定理 + 4 条完整有限域定理），以及 Kani 在生产 Rust 代码上的穷举与全 32 位符号验证；不声称对完整 AST 表达式遍历或 `BTreeSet` 容器实现的端到端 G4 证明。

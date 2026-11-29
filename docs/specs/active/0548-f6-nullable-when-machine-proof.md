# SPEC-0548：F6 第四十六片 `type_checking/nullable_when` 与 `control_body` 域互斥与尾表达式解包双轨证明

> **性质**：交付合同 · **状态**：in-progress · **读取时机**：实施或验收 F6 第四十六片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 2 / Type Checking 形式化验证 F6 第四十六片 |
| 前置 Spec | [SPEC-0547](0547-f6-flow-effects-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

将 `crates/lang-frontend/src/type_checking/nullable_when.rs`（`WhenDomain::is_empty`、`WhenDomain::is_non_null`）与 `crates/lang-frontend/src/type_checking/control_body.rs`（`function_end_span`、`tail_expression`、`null_expression`）中的有限域 `Null` 扫描、域判空/判非空互斥逻辑、函数体尾 `}` 范围起点与控制尾/`null` 表达式解包步进抽离至零分配共享纯内核 `crates/lang-frontend/src/type_checking/nullable_when_kernel.rs`，由生产代码与 Kani harness 直接共享，补齐双轨机器证明（累计至 46 片 / 282 条 Lean 4 定理 / 131 个 Kani harness）。不改变任何类型检查语义或公开 Rust API。

### 1.1 证明对象与源码对应

共 6 条 Lean 4 定理（3 条 `unbounded` + 3 条 `complete finite domain`）：

1. **`whenDomain_empty_and_nonNull_disjoint`（`unbounded`）**：对任意 `WhenDomainTag`、`finiteLen : Nat` 与 `containsNull : Bool`，空域与非空证明严格互斥。
2. **`whenDomain_finite_exact`（`unbounded`）**：对任意长度 `atoms : List Atom`，有限域判空等价于 `atoms = []`，判非空等价于 `atoms ≠ [] ∧ .null ∉ atoms`。
3. **`functionEndSpanStart_bounds`（`unbounded`）**：对任意 `spanEnd : Nat`，`functionEndSpanStart` 恒满足 `≤ spanEnd` 且以 `}` 结尾且 `spanEnd > 0` 时精确减 1。
4. **`whenDomain_open_variants_exact`（`complete finite domain`）**：精确刻画 `Empty` / `Null` / `NonNull` / `Nullable` 四个非有限域变体的判空与判非空真值表。
5. **`controlBodyTailStep_exact_partition`（`complete finite domain`）**：精确划分 `ControlBodyStmtKind × Bool` 的尾表达式步进动作。
6. **`nullExprStep_exact_partition`（`complete finite domain`）**：精确划分 `NullExprShape` 的 `Group` 解包、`NullLiteral` 命中与 `Other` 停止动作。

### 1.2 Kani 有界验证（生产共享内核）

在 `crates/lang-frontend/src/type_checking/nullable_when_kernel_kani.rs` 中提供 3 个零堆分配 harness：

- `verify_when_domain_predicates_disjoint_and_finite_len_6`：在长度 `<= 6` 的任意有限域原子序列与全部 `WhenDomainTag` 上验证 `atoms_contain_null`、`when_domain_is_empty`、`when_domain_is_non_null` 及二者互斥性。
- `verify_function_end_span_start_full_usize_domain`：在全 64 位 `usize × bool` 符号域上验证零下溢与范围起点不变量。
- `verify_control_body_and_null_expr_steps_len_6`：穷举 `control_body_tail_step`，并在长度 `<= 6` 的任意括号链上验证 `null_expr_step` 解包循环与首非-Group 查找等价。

## 2. 证据账本

### 2.1 Lean 4 公理审计（`#print axioms` 实测）

```text
'F6NullableWhen.whenDomain_empty_and_nonNull_disjoint' depends on axioms: [propext]
'F6NullableWhen.whenDomain_finite_exact' depends on axioms: [propext]
'F6NullableWhen.functionEndSpanStart_bounds' depends on axioms: [propext, Quot.sound]
'F6NullableWhen.whenDomain_open_variants_exact' depends on axioms: [propext]
'F6NullableWhen.controlBodyTailStep_exact_partition' depends on axioms: [propext]
'F6NullableWhen.nullExprStep_exact_partition' depends on axioms: [propext]
```

### 2.2 诚实边界声明

本片证明覆盖 `nullable_when_kernel.rs` 的纯规则内核与对应 Lean 4 抽象模型（其中 3 条为无界自然数/列表定理，3 条为完整有限域定理），以及 Kani 在生产 Rust 代码上的有界/全标量符号验证；不声称对完整 `nullable_when` 推导引擎或 Phase 2 类型检查器的端到端 G4 证明。

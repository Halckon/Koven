# SPEC-0564：F6 第六十二片 `type_checking/constant_evaluation` 逻辑二元短路、负整数字面量直通与求值步进分流双轨证明

> **性质**：交付合同 · **状态**：in-progress · **读取时机**：实施或验收 F6 第六十二片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Type Checking / Constant Evaluation 形式化验证 F6 第六十二片 |
| 前置 Spec | [SPEC-0563](0563-f6-callable-provenance-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

将 `crates/lang-frontend/src/type_checking/constant_evaluation.rs` 中迭代常量求值器的逻辑二元短路判定（`false && _` / `true || _`）、负整数字面量直通判定与 `Step::Prefix`/`Step::Binary` 严格短路步进分流抽离至零分配共享纯内核 `crates/lang-frontend/src/type_checking/constant_evaluation_kernel.rs`，由生产代码与 Kani harness 直接共享（累计 **62 片 / 378 条 Lean 4 定理 / 179 个 Kani harness**）。不改变任何常量求值语义或公开 Rust API。

### 1.1 证明对象与源码对应

共 6 条 Lean 4 定理（全部 6 条为 `complete finite domain`）：

1. **`shortCircuit_and_iff_false`（`complete finite domain`）**：`&&` 短路当且仅当左操作数为 `some false`。
2. **`shortCircuit_or_iff_true`（`complete finite domain`）**：`||` 短路当且仅当左操作数为 `some true`。
3. **`shortCircuit_nonLogical_always_false`（`complete finite domain`）**：非逻辑二元运算符恒不短路。
4. **`shortCircuit_nonBool_always_false`（`complete finite domain`）**：非布尔左值（`none`）对任意二元运算符恒不短路。
5. **`negIntFold_iff_minus_and_int`（`complete finite domain`）**：负整数字面量直通当且仅当一元运算符为 `minus` 且操作数为整数字面量。
6. **`stepEval_missingOperand_vs_present`（`complete finite domain`）**：缺操作数恒返回 `.missingOperand`；有操作数时结果精确由 `evalOk` 决定。

### 1.2 Kani 有界验证与单元测试覆盖

- **Kani（`constant_evaluation_kernel_kani.rs`，3 个零堆分配 harness）**：
  - `verify_logical_binary_short_circuits_exhaustive`：全 `Option<bool> × BinaryOperator`（全部 25 种运算符）穷举验证短路精确性。
  - `verify_should_fold_negative_integer_literal_exhaustive`：全 `PrefixOperator × bool` 域验证负字面量直通判定。
  - `verify_classify_step_eval_short_circuit_exhaustive`：全状态域验证缺操作数时不调用求值闭包及三态返回值精确性。
- **Rust 单元测试（`constant_evaluation_kernel_tests.rs`）与 `constant_evaluation_tests.rs` 原有测试**：以 `panic!` 回调验证缺操作数短路并回归完整常量求值。

## 2. 证据账本

### 2.1 Lean 4 公理审计（`#print axioms` 实测）

```text
'F6ConstantEvaluation.shortCircuit_and_iff_false' depends on axioms: [propext]
'F6ConstantEvaluation.shortCircuit_or_iff_true' depends on axioms: [propext]
'F6ConstantEvaluation.shortCircuit_nonLogical_always_false' does not depend on any axioms
'F6ConstantEvaluation.shortCircuit_nonBool_always_false' does not depend on any axioms
'F6ConstantEvaluation.negIntFold_iff_minus_and_int' depends on axioms: [propext]
'F6ConstantEvaluation.stepEval_missingOperand_vs_present' depends on axioms: [propext]
```

### 2.2 诚实边界声明

本片证明覆盖 `constant_evaluation_kernel.rs` 的 3 个纯控制门内核（Lean 4 证明有限域布尔/枚举模型，Kani 在生产 Rust 代码上穷举验证精确性与短路回调）；迭代栈调度与字符串分段拼接由既有 `constant_evaluation_tests` 及 `SPEC-0541`（`constant_value` + `string_length`）分别覆盖，不声称整求值器端到端 G4 证明。

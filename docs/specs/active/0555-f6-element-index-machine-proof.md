# SPEC-0555：F6 第五十三片 `ownership_checking/element_index` 有符号 `i128` 索引折叠与溢出拒绝双轨证明

> **性质**：交付合同 · **状态**：in-progress · **读取时机**：实施或验收 F6 第五十三片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 3 / Ownership Checking 形式化验证 F6 第五十三片 |
| 前置 Spec | [SPEC-0554](0554-f6-borrow-last-use-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

将 `crates/lang-frontend/src/ownership_checking/element_index.rs` 中逻辑元素索引的无符号 `u128` 幅值转 `i128` 边界校验、一元 `+`/`-` 受检折叠与 `Unknown` 吸收抽离至零分配共享纯内核 `crates/lang-frontend/src/ownership_checking/element_index_kernel.rs`，由生产代码与 Kani harness 直接共享（累计 **53 片 / 324 条 Lean 4 定理 / 152 个 Kani harness**）。不改变任何元素索引身份判定或公开 Rust API。

### 1.1 证明对象与源码对应

共 6 条 Lean 4 定理（5 条 `unbounded` + 1 条 `complete finite domain`）：

1. **`foldIntegerMagnitude_some_iff_le_max`（`unbounded`）**：对任意自然数幅值 `m : Nat`，转换成功当且仅当 `m ≤ 2^127 - 1`。
2. **`foldPrefixPlus_identity`（`unbounded`）**：一元正号在任意 `Option Int` 上恒为恒等映射。
3. **`foldPrefixMinus_overflow_iff_min`（`unbounded`）**：在 `i128` 值域 `[minI128, maxI128]` 内，受检取反溢出返回 `none` 当且仅当 `x = minI128`。
4. **`foldPrefixMinus_involutive_nonMin`（`unbounded`）**：在非最小值域 `(minI128, maxI128]` 上，两次受检取反构成精确对合律。
5. **`foldPrefixIdentity_unknown_absorbing`（`complete finite domain`）**：`Unknown` 对任意一元符号折叠均保持吸收。
6. **`foldPrefixIdentity_plus_known`（`unbounded`）**：一元正号在任意已知整数 `x : Int` 上保持 `Known(x)` 恒等。

### 1.2 Kani 有界验证（生产共享内核）

在 `crates/lang-frontend/src/ownership_checking/element_index_kernel_kani.rs` 中提供 3 个零堆分配 harness：

- `verify_fold_integer_magnitude_full_u128_domain`：在全 128 位 `u128` 符号域上验证幅值边界与 `ElementIndexIdentity` 映射精确性。
- `verify_fold_prefix_minus_overflow_and_involution_full_i128_domain`：在全 128 位 `i128` 符号域上验证 `i128::MIN` 溢出拒绝与非 `MIN` 对合律。
- `verify_fold_prefix_identity_unknown_absorbing_and_exact_full_i128_domain`：在全 128 位 `i128` 符号域上验证 `Unknown` 吸收与 `+`/`-` 折叠精确性。

## 2. 证据账本

### 2.1 Lean 4 公理审计（`#print axioms` 实测）

```text
'F6ElementIndex.foldIntegerMagnitude_some_iff_le_max' depends on axioms: [propext]
'F6ElementIndex.foldPrefixPlus_identity' does not depend on any axioms
'F6ElementIndex.foldPrefixMinus_overflow_iff_min' depends on axioms: [propext, Quot.sound]
'F6ElementIndex.foldPrefixMinus_involutive_nonMin' depends on axioms: [propext, Classical.choice, Quot.sound]
'F6ElementIndex.foldPrefixIdentity_unknown_absorbing' does not depend on any axioms
'F6ElementIndex.foldPrefixIdentity_plus_known' does not depend on any axioms
```

### 2.2 诚实边界声明

本片证明覆盖 `element_index_kernel.rs` 的有符号 `i128` 索引折叠纯内核与对应 Lean 4 整数模型（5 条无界定理 + 1 条完整有限域定理），以及 Kani 在生产 Rust 代码上的全 128 位 `u128`/`i128` 符号验证；不声称对 AST 括号递归遍历或源码切片词法解码的端到端 G4 证明。

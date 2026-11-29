# SPEC-0561：F6 第五十九片 `type_checking/canonical` 规范化类型表槽位规划、后缀截断计数与索引边界双轨证明

> **性质**：交付合同 · **状态**：in-progress · **读取时机**：实施或验收 F6 第五十九片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Type Checking / Canonical Type Table 形式化验证 F6 第五十九片 |
| 前置 Spec | [SPEC-0560](0560-f6-unit-recovery-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

将 `crates/lang-frontend/src/type_checking/canonical.rs` 中 `CanonicalTypeTable` 的 `intern` 槽位规划、`discard_after`/`take_after` 后缀截断边界计数以及 `get` 索引范围门禁抽离至零分配共享纯内核 `crates/lang-frontend/src/type_checking/canonical_kernel.rs`，由生产代码与 Kani harness 直接共享（累计 **59 片 / 360 条 Lean 4 定理 / 170 个 Kani harness**）。不改变任何类型表行为、`BTreeMap` 结构去重实现或公开 Rust API。

### 1.1 证明对象与源码对应

共 6 条 Lean 4 定理（全部 6 条为 **无界 `Nat` 定理 / `unbounded`**）：

1. **`internSlot_existing_preserves_index`（`unbounded`）**：命中既有条目时复用原索引且表长不变。
2. **`internSlot_fresh_appends_at_len`（`unbounded`）**：未命中时在表尾 `len` 追加，且表长严格加 1。
3. **`suffixSplit_valid_exact`（`unbounded`）**：`checkpoint ≤ len` 时返回 `some (cp, len - cp)` 且满足长度守恒 `cp + (len - cp) = len`。
4. **`suffixSplit_outOfBounds_none`（`unbounded`）**：`len < checkpoint` 时恒返回 `none`。
5. **`suffixSplit_at_len_removes_zero`（`unbounded`）**：在当前表尾截断时移除数量恒为 0。
6. **`validEntryIndex_iff_lt`（`unbounded`）**：索引有效当且仅当 `idx < len`，否则返回 `none`。

### 1.2 Kani 有界验证与单元测试覆盖

- **Kani（`canonical_kernel_kani.rs`，3 个零堆分配 harness，全 `usize` 符号域）**：
  - `verify_plan_intern_slot_full_usize_domain`：全 `Option<usize> × usize` 域验证 `Existing`/`Append` 决策精确性。
  - `verify_suffix_split_counts_full_usize_domain`：全 `usize × usize` 域验证 `checked_sub` 无溢出、守恒性及越界返回 `None`。
  - `verify_valid_entry_index_full_usize_domain`：全 `usize × usize` 域验证索引边界门禁精确性。
- **Rust 单元测试（`canonical_kernel_tests.rs`）与 `canonical.rs` 原有测试**：验证具体边界案例以及 `TypeTable`/`UnitTypeTable` 实际 `Vec`+`BTreeMap` 行为。

## 2. 证据账本

### 2.1 Lean 4 公理审计（`#print axioms` 实测）

```text
'F6CanonicalTable.internSlot_existing_preserves_index' depends on axioms: [propext]
'F6CanonicalTable.internSlot_fresh_appends_at_len' depends on axioms: [propext]
'F6CanonicalTable.suffixSplit_valid_exact' depends on axioms: [propext]
'F6CanonicalTable.suffixSplit_outOfBounds_none' depends on axioms: [propext]
'F6CanonicalTable.suffixSplit_at_len_removes_zero' depends on axioms: [propext]
'F6CanonicalTable.validEntryIndex_iff_lt' depends on axioms: [propext]
```

### 2.2 诚实边界声明

本片证明覆盖 `canonical_kernel.rs` 的纯整数索引/计数内核（Lean 4 在无界 `Nat` 模型中证明 6 条定理，Kani 在全 `usize` 符号域验证生产 Rust 实现）；`CanonicalTypeTable` 的 `Vec`/`BTreeMap` 容器存储与结构去重由原有 Rust 测试覆盖，不声称容器操作零分配或整表端到端 G4 证明。

# SPEC-0553：F6 第五十一片 `ownership_checking/loop_no_carry` 8 阶段生命周期状态机与锁存双轨证明

> **性质**：交付合同 · **状态**：in-progress · **读取时机**：实施或验收 F6 第五十一片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 3 / Ownership Checking 形式化验证 F6 第五十一片 |
| 前置 Spec | [SPEC-0552](0552-f6-constant-graph-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

将 `crates/lang-frontend/src/ownership_checking/loop_no_carry.rs` 中 `Frame<S, B>` 的 8 阶段无跨轮携带生命周期协议（`Unclaimed → Acquiring → Live ↔ Returning/Released → Removing → Ended → Closed`）与不可逆 `valid` 锁存抽离至零分配共享纯内核 `crates/lang-frontend/src/ownership_checking/loop_no_carry_kernel.rs`，由生产代码与 Kani harness 直接共享（累计 **51 片 / 312 条 Lean 4 定理 / 146 个 Kani harness**），顺带修复 Slice 48 `result_source_kernel_kani.rs` 第 50 行的 future-incompat 宏分号警告。不改变任何所有权检查行为或公开 Rust API。

### 1.1 证明对象与源码对应

共 6 条 Lean 4 定理（全部 6 条均为 `unbounded`，覆盖任意自然数计数 `next : Nat` 与 `consumerCount : Nat`）：

1. **`invalid_latch_absorbing`（`unbounded`）**：一旦 `valid = false`，全部 8 个转移函数均不可逆地保持 `valid = false`。
2. **`finish_requires_valid_closed`（`unbounded`）**：`canFinish` 为真严格要求 `valid = true` 且处于 `closed` 阶段。
3. **`close_requires_ended_and_valid`（`unbounded`）**：`transitionClose` 仅可从有效 `ended` 阶段进入有效 `closed` 阶段。
4. **`removing_requires_all_consumers_completed`（`unbounded`）**：`transitionRemoving` 成功严格要求处于 `live` 阶段且已完成全部 `consumerCount` 个消费者。
5. **`complete_increments_next_and_returns_live`（`unbounded`）**：`transitionComplete` 成功严格要求处于 `released` 阶段，精确递进 `next + 1` 并返回 `live` 阶段。
6. **`claim_to_acquired_exact`（`unbounded`）**：`Unclaimed → Acquiring → Live` 两步组合有效当且仅当全部前置条件成立。

### 1.2 Kani 有界验证（生产共享内核）

在 `crates/lang-frontend/src/ownership_checking/loop_no_carry_kernel_kani.rs` 中提供 3 个零堆分配 harness：

- `verify_no_carry_invalid_latch_absorbing_all_steps`：在全符号状态域上验证 `valid = false` 对全部 8 个转移及 `is_closed`/`allows_acquire`/`can_finish` 的吸收性。
- `verify_no_carry_complete_overflow_and_step_full_usize_domain`：在全 64 位 `usize` 域上验证 `checked_add(1)` 溢出时锁存 `valid = false`，非溢出时精确递增 `next` 并返回 `Live`。
- `verify_no_carry_consumer_gate_and_close_finish_soundness`：在全 64 位 `usize` 域上验证 `removing` 消费者计数门、`close` 与 `can_finish` 的阶段完备性。

## 2. 证据账本

### 2.1 Lean 4 公理审计（`#print axioms` 实测）

```text
'F6LoopNoCarry.invalid_latch_absorbing' depends on axioms: [propext]
'F6LoopNoCarry.finish_requires_valid_closed' depends on axioms: [propext]
'F6LoopNoCarry.close_requires_ended_and_valid' depends on axioms: [propext, Classical.choice, Quot.sound]
'F6LoopNoCarry.removing_requires_all_consumers_completed' depends on axioms: [propext, Quot.sound]
'F6LoopNoCarry.complete_increments_next_and_returns_live' depends on axioms: [propext]
'F6LoopNoCarry.claim_to_acquired_exact' depends on axioms: [propext]
```

### 2.2 诚实边界声明

本片证明覆盖 `loop_no_carry_kernel.rs` 的 8 阶段协议状态机纯内核与对应 Lean 4 无界自然数模型，以及 Kani 在生产 Rust 代码上的全 64 位 `usize` 符号验证；不声称对 `Frame<S, B>` 外部快照适配或整个 Phase 3 循环所有权分析的端到端 G4 证明。

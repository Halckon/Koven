# SPEC-0562：F6 第六十片 `ownership_checking/cleanup_condition` 多路决策 DAG 代数化简、均匀折叠与分支边界双轨证明

> **性质**：交付合同 · **状态**：done · **读取时机**：实施或验收 F6 第六十片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | done |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Ownership Checking / Cleanup Condition 形式化验证 F6 第六十片 |
| 前置 Spec | [SPEC-0561](0561-f6-canonical-table-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

将 `crates/lang-frontend/src/ownership_checking/cleanup_condition.rs` 中多路决策 DAG 的布尔终端化简（吸收律、单位律、幂等律、交换律）、均匀分支折叠及分支选择边界校验抽离至零分配共享纯内核 `crates/lang-frontend/src/ownership_checking/cleanup_condition_kernel.rs`，由单文件所有权测试路径（`#[cfg(test)]`）与 Kani harness（`#[cfg(kani)]`）直接共享（累计 **60 片 / 366 条 Lean 4 定理 / 173 个 Kani harness**）。该内核仅在 `test` / `kani` 构建中编译，常规前端生产构建不执行该路径；不改变任何清理条件构建行为或公开 Rust API。

### 1.1 证明对象与源码对应

共 6 条 Lean 4 定理（5 条 **无界 `Nat` / `List Nat` 定理 `unbounded`** + 1 条 `complete finite domain`）：

1. **`reduceCombine_absorbing_left_right`（`unbounded`）**：吸收元在左右两侧均恒吸收任意条件编号。
2. **`reduceCombine_identity_left_right`（`unbounded`）**：单位元在左右两侧均恒保持另一操作数不变。
3. **`reduceCombine_idempotent`（`unbounded`）**：终端化简满足无界幂等律 `reduceCombine x x conj = some x`。
4. **`reduceCombine_commutative`（`unbounded`）**：终端化简对任意 `(x, y : Nat)` 满足交换律。
5. **`whenAlternativeIndex_lt_two`（`complete finite domain`）**：`when` alternative 分支下标恒小于 2，且为 0 当且仅当 `matched = true`。
6. **`uniformBranchTarget_all_eq`（`unbounded`）**：非空分支列表折叠为 `some x` 当且仅当后续所有元素均等于 `x`。

### 1.2 Kani 有界验证与单元测试覆盖

- **Kani（`cleanup_condition_kernel_kani.rs`，3 个零堆分配 harness）**：
  - `verify_reduce_combine_terminal_algebra_full_usize`：全 `usize × usize × bool` 符号域验证交换律、幂等律、吸收律、单位律与非终端返回 `None`。
  - `verify_uniform_branch_target_bounded_4`（`#[kani::unwind(6)]`）：`len ≤ 4` 符号切片验证均匀折叠与短路行为。
  - `verify_branch_selection_and_when_alternative_index`：全 `usize × usize` 域验证分支边界与 `when` 下标映射。
- **Rust 单元测试（`cleanup_condition_kernel_tests.rs`）与 `cleanup_condition.rs` 原有测试**：覆盖合取/析取终端化简、均匀折叠及真实 `CleanupConditions` 多路决策树求值。

## 2. 证据账本

### 2.1 Lean 4 公理审计（`#print axioms` 实测）

```text
'F6CleanupCondition.reduceCombine_absorbing_left_right' depends on axioms: [propext, Quot.sound]
'F6CleanupCondition.reduceCombine_identity_left_right' depends on axioms: [propext, Quot.sound]
'F6CleanupCondition.reduceCombine_idempotent' depends on axioms: [propext, Quot.sound]
'F6CleanupCondition.reduceCombine_commutative' depends on axioms: [propext, Quot.sound]
'F6CleanupCondition.whenAlternativeIndex_lt_two' depends on axioms: [propext]
'F6CleanupCondition.uniformBranchTarget_all_eq' depends on axioms: [propext, Classical.choice, Quot.sound]
```

### 2.2 诚实边界声明

本片证明覆盖 `cleanup_condition_kernel.rs` 的纯代数化简、均匀折叠与边界门禁内核（Lean 4 证明 5 条无界定理与 1 条有限域定理，Kani 验证测试/验证共用 Rust 内核函数）；`cleanup_condition_kernel` 仅在 `#[cfg(any(test, kani))]` 下编译，`cleanup_condition.rs` 中的接入点仅在 `#[cfg(test)]` 下启用，常规前端生产构建不执行该路径，因此本片验收范围限定为测试路径与 Kani 证明路径，不计入生产调用路径覆盖。`CleanupConditions` 的 `BTreeMap` 去重表与递归 `combine` 遍历由原有 Rust 测试覆盖，不声称容器操作零分配或全树端到端 G4 证明。

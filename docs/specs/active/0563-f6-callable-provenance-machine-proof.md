# SPEC-0563：F6 第六十一片 `ownership_checking/callable_provenance/graph` 平坦来源半格、高度界与均匀合并折叠双轨证明

> **性质**：交付合同 · **状态**：in-progress · **读取时机**：实施或验收 F6 第六十一片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Ownership Checking / Callable Provenance 形式化验证 F6 第六十一片 |
| 前置 Spec | [SPEC-0562](0562-f6-cleanup-condition-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

将 `crates/lang-frontend/src/ownership_checking/callable_provenance/graph.rs` 中的高度为 2 的平坦来源半格（`OriginValue<O>`：`Bottom < Known(O) < Unknown`）、叶子有效性映射与均匀合并输入折叠抽离至零分配共享纯内核 `crates/lang-frontend/src/ownership_checking/callable_provenance/graph_kernel.rs`，由生产代码与 Kani harness 直接共享（累计 **61 片 / 372 条 Lean 4 定理 / 176 个 Kani harness**）。不改变任何不动点求解行为或公开 Rust API。

### 1.1 证明对象与源码对应

共 6 条 Lean 4 定理（全部 6 条为 **无界 `Nat` 定理 / `unbounded`**）：

1. **`join_comm`（`unbounded`）**：平坦来源半格 `join` 满足交换律。
2. **`join_assoc`（`unbounded`）**：平坦来源半格 `join` 满足结合律。
3. **`join_idem`（`unbounded`）**：平坦来源半格 `join` 满足幂等律。
4. **`join_bottom_and_top`（`unbounded`）**：`bottom` 为单位元，`unknown` 为吸收元。
5. **`join_height_bound`（`unbounded`）**：半格秩单调递增且严格受限于高度 2（形式化支撑工作表不动点"每节点最多上升两次"的终止前提）。
6. **`leaf_and_extract_exact`（`unbounded`）**：叶子构造与唯一来源提取精确互逆。

### 1.2 Kani 有界验证与单元测试覆盖

- **Kani（`graph_kernel_kani.rs`，3 个零堆分配 harness）**：
  - `verify_origin_value_lattice_laws_full_u32`：全 `u32` 来源域验证交换律、结合律、幂等律、单位元/吸收元与高度界 ≤ 2。
  - `verify_leaf_and_extract_origin_full_u32`：全 `u32 × bool` 域验证叶子构造与提取精确性。
  - `verify_collapse_merge_inputs_bounded_4`（`#[kani::unwind(6)]`）：`len ≤ 4` 符号切片验证空输入默认折叠与均匀输入短路折叠。
- **Rust 单元测试（`graph_kernel_tests.rs`）**：覆盖平坦半格边界与均匀/混合合并输入折叠。

## 2. 证据账本

### 2.1 Lean 4 公理审计（`#print axioms` 实测）

```text
'F6CallableProvenance.join_comm' depends on axioms: [propext, Quot.sound]
'F6CallableProvenance.join_assoc' depends on axioms: [propext, Quot.sound]
'F6CallableProvenance.join_idem' depends on axioms: [propext, Quot.sound]
'F6CallableProvenance.join_bottom_and_top' depends on axioms: [propext]
'F6CallableProvenance.join_height_bound' depends on axioms: [propext, Quot.sound]
'F6CallableProvenance.leaf_and_extract_exact' depends on axioms: [propext]
```

### 2.2 诚实边界声明

本片证明覆盖 `callable_provenance/graph_kernel.rs` 的平坦半格代数内核与均匀合并折叠（Lean 4 证明 6 条无界定理，Kani 验证生产 Rust 函数）；`Graph::solve` 的 `VecDeque` 工作表迭代及 `OriginState` 的 `BTreeMap` 绑定合流由既有 Rust 测试覆盖，不声称容器操作零分配或整图端到端 G4 证明。

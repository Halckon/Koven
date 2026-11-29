# SPEC-0552：F6 第五十片 `type_checking/constant_graph` SCC 循环过滤与短路自环检测双轨证明

> **性质**：交付合同 · **状态**：in-progress · **读取时机**：实施或验收 F6 第五十片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 2 / Type Checking 形式化验证 F6 第五十片 |
| 前置 Spec | [SPEC-0551](0551-f6-handoff-gate-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

将 `crates/lang-frontend/src/type_checking/constant_graph.rs` 中 Kosaraju 强连通分量（SCC）的循环输出过滤与短路自环检测抽离至零分配共享纯内核 `crates/lang-frontend/src/type_checking/constant_graph_kernel.rs`（`has_self_loop`、`should_emit_scc_component_by`），完整保留短路求值语义（当 `include_acyclic` 或 `component_len > 1` 时绝不扫描邻接表），由生产代码与 Kani harness 直接共享，达成 50 片双轨机器证明里程碑（累计 **50 片 / 306 条 Lean 4 定理 / 143 个 Kani harness**）。不改变任何常量依赖图行为或公开 Rust API。

### 1.1 证明对象与源码对应

共 6 条 Lean 4 定理（5 条 `unbounded` + 1 条 `complete finite domain`）：

1. **`hasSelfLoop_iff_mem`（`unbounded`）**：对任意 `root : Nat` 与任意长度邻接表 `succs : List Nat`，`hasSelfLoop root succs = true` 当且仅当 `root ∈ succs`。
2. **`hasSelfLoop_append`（`unbounded`）**：对任意两段后继列表 `xs, ys : List Nat`，`hasSelfLoop` 满足拼接同态律。
3. **`shortCircuit_implies_emit_true`（`unbounded`）**：对任意分量大小 `len : Nat`，当短路条件成立（无需扫描自环）时，分量恒输出且与 `selfLoop` 无关。
4. **`emit_monotone_in_includeAcyclic`（`unbounded`）**：对任意 `len : Nat` 与 `selfLoop : Bool`，`includeAcyclic = true` 严格包含全部循环分量。
5. **`multiNode_component_always_cyclic`（`unbounded`）**：任意大小 `len ≥ 2` 的 SCC 分量恒为循环分量，与是否含自环无关。
6. **`singleton_component_cyclic_iff_selfLoop`（`complete finite domain`）**：单节点 SCC（`len = 1`）在仅循环模式下输出当且仅当存在自环。

### 1.2 Kani 有界验证（生产共享内核）

在 `crates/lang-frontend/src/type_checking/constant_graph_kernel_kani.rs` 中提供 3 个零堆分配 harness：

- `verify_has_self_loop_exact_and_append_homomorphism_len_6`：在总长度 `<= 6` 的任意邻接表拼接上验证 `has_self_loop` 成员精确性与同态律。
- `verify_should_emit_scc_component_short_circuit_full_usize_domain`：在全 64 位 `usize` 符号域上验证 `should_emit_scc_component_by` 的精确输出条件与严格短路回调次数。
- `verify_should_emit_scc_component_monotonicity_full_usize_domain`：在全 64 位 `usize` 符号域上验证单调性、多节点恒循环与单节点等价自环不变量。

## 2. 证据账本

### 2.1 Lean 4 公理审计（`#print axioms` 实测）

```text
'F6ConstantGraph.hasSelfLoop_iff_mem' depends on axioms: [propext, Quot.sound]
'F6ConstantGraph.hasSelfLoop_append' depends on axioms: [propext, Quot.sound]
'F6ConstantGraph.shortCircuit_implies_emit_true' depends on axioms: [propext]
'F6ConstantGraph.emit_monotone_in_includeAcyclic' depends on axioms: [propext]
'F6ConstantGraph.multiNode_component_always_cyclic' depends on axioms: [propext]
'F6ConstantGraph.singleton_component_cyclic_iff_selfLoop' does not depend on any axioms
```

### 2.2 诚实边界声明

本片证明覆盖 `constant_graph_kernel.rs` 的纯规则内核与对应 Lean 4 抽象模型（其中 5 条为无界自然数/列表定理，1 条为完整有限域定理），以及 Kani 在生产 Rust 代码上的有界/全 64 位符号验证；不声称对完整 Kosaraju DFS 图遍历或 Phase 2 常量求值器的端到端 G4 证明。

# SPEC-0592：F6 `lang-lsp/definition` 半开/右边界匹配互斥、重命名基数门禁与引用声明过滤双轨证明

> **性质**：交付合同 · **状态**：in-progress · **读取时机**：实施或验收 `lang-lsp/definition` 局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 6 / `lang-lsp` 形式化验证（轨道 B 剩余内核批） |
| 前置 Spec | [SPEC-0576](../../archive/specs/0576-f6-lsp-code-actions-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0576](../../archive/specs/0576-f6-lsp-code-actions-machine-proof.md) 确立的双轨路线，对 `crates/lang-lsp/src/definition.rs` 的定义索引严格左闭右开匹配、右边界回退匹配、引用声明过滤与重命名目标基数门禁提取零堆分配共享纯内核 `crates/lang-lsp/src/definition_kernel.rs`，补齐 Lean 4 + Kani 双轨机器证明（新增 6 条 Lean 4 定理 + 3 个 Kani harness）。不改变任何现有跳转定义、引用查找或重命名规划行为。

### 1.1 证明对象与源码对应

- `span_strictly_contains` / `span_at_right_boundary`（`definition_kernel.rs` ↔ `targets_at` / `entry_at`）：
  - **定理 1（`strict_and_right_disjoint`，`unbounded`）**：严格内部匹配与右边界回退匹配恒互斥。
  - **定理 2（`empty_span_never_matches`，`unbounded`）**：空/倒置区间（`stop ≤ start`）两类匹配均恒为 `false`。
- `classify_rename_target_arity`（`definition_kernel.rs` ↔ `plan_rename_at`）：
  - **定理 3（`classifyRenameArity_empty_iff`，`unbounded`）**：返回 `Empty` 当且仅当 `n = 0`。
  - **定理 4（`classifyRenameArity_single_iff`，`unbounded`）**：返回 `Single` 当且仅当 `n = 1`。
  - **定理 5（`classifyRenameArity_sharedOverload_iff`，`unbounded`）**：返回 `SharedOverload` 当且仅当 `n ≥ 2`。
- `should_include_reference`（`definition_kernel.rs` ↔ `references_at`）：
  - **定理 6（`shouldIncludeReference_nonDecl_always`，`complete finite domain`）**：非声明条目无论 `include_declaration` 取何值恒被收录。

### 1.2 Kani 有界验证（直接生产 Rust 共享内核）

在 `crates/lang-lsp/src/definition_kernel_kani.rs` 提供 3 个零堆分配 harness：
- `verify_lsp_definition_strict_and_right_boundary_disjoint_full_usize`
- `verify_lsp_definition_rename_arity_partition_full_usize`
- `verify_lsp_definition_should_include_reference_exhaustive`

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨 5 条定理为 `proved (model, unbounded)`、1 条定理为 `proved (model, complete finite domain)`；Kani 轨为 `validated (bounded Rust)`。
- 不引入任何外部 Cargo 依赖；Lean 4 工程 `formal/parser/f6_lsp_definition/` 仅依赖 Lean 4 核心库（零 Mathlib）。
- 不修改任何定义索引查询或重命名错误分类行为。

## 3. 验收清单

- [x] `formal/parser/f6_lsp_definition/F6LspDefinition.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6LspDefinition.lean`（6 条定理：5 `unbounded` + 1 `complete finite domain`，零 `sorry`、零警告）；`#print axioms` 实测：`shouldIncludeReference_nonDecl_always` 零公理依赖，`classifyRenameArity_empty_iff` 仅依赖 `[propext]`，`strict_and_right_disjoint`、`empty_span_never_matches` 与 `classifyRenameArity_sharedOverload_iff` 仅依赖 `[propext, Quot.sound]`，`classifyRenameArity_single_iff` 仅依赖 `[propext, Classical.choice, Quot.sound]`
- [x] `crates/lang-lsp/src/definition_kernel_tests.rs` 与 `definition::tests`、`cargo clippy -p lang-lsp --all-targets -- -D warnings`、`cargo fmt --check` 及本机 Kani 0.68.0 验证通过
- [x] 已接入 `parser-formal-f6.yml`，双轨本地验证通过并随本批归档至 `docs/archive/specs/`

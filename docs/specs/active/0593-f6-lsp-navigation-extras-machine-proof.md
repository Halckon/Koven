# SPEC-0593：F6 `lang-lsp/navigation_extras` 折叠尾行裁剪、连续行注释归并与最内层表达式偏序双轨证明

> **性质**：交付合同 · **状态**：in-progress · **读取时机**：实施或验收 `lang-lsp/navigation_extras` 局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 6 / `lang-lsp` 形式化验证（轨道 B 剩余内核批） |
| 前置 Spec | [SPEC-0592](0592-f6-lsp-definition-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0592](0592-f6-lsp-definition-machine-proof.md) 推进轨道 B，对 `crates/lang-lsp/src/navigation_extras.rs` 的多行区域折叠尾行裁剪、连续 `//` 行注释归并状态机以及 `type_definition` 最内层包含表达式严格偏序提取零堆分配共享纯内核 `crates/lang-lsp/src/navigation_extras_kernel.rs`，补齐 Lean 4 + Kani 双轨机器证明（新增 6 条 Lean 4 定理 + 3 个 Kani harness）。不改变任何现有 `foldingRange` / `typeDefinition` / `implementation` 行为。

### 1.1 证明对象与源码对应

- `region_fold_end_line`（`navigation_extras_kernel.rs` ↔ `push_region_fold`）：
  - **定理 1（`regionFoldEndLine_none_iff`，`unbounded`）**：返回 `none` 当且仅当 `endLine ≤ startLine`。
  - **定理 2（`regionFoldEndLine_bounds`，`unbounded`）**：任意有效折叠尾行满足 `startLine < out ≤ endLine` 且裁剪行数 `endLine - out ≤ 1`。
- `step_comment_run`（`navigation_extras_kernel.rs` ↔ `folding_ranges`）：
  - **定理 3（`stepCommentRun_extend_adjacent`，`unbounded`）**：严格相邻行 `line = e + 1` 扩展区间并保持 `s < e + 1`。
  - **定理 4（`stepCommentRun_nonAdjacent_flushes`，`unbounded`）**：非相邻行冲刷旧区间并以 `(line, line)` 开启新区间。
- `should_replace_innermost_expr`（`navigation_extras_kernel.rs` ↔ `type_definition`）：
  - **定理 5（`shouldReplaceInnermost_irrefl`，`unbounded`）**：非自反性。
  - **定理 6（`shouldReplaceInnermost_trans`，`unbounded`）**：传递性。

### 1.2 Kani 有界验证（直接生产 Rust 共享内核）

在 `crates/lang-lsp/src/navigation_extras_kernel_kani.rs` 提供 3 个零堆分配 harness：
- `verify_lsp_nav_region_fold_end_line_full_u32`
- `verify_lsp_nav_comment_run_step_full_u32`
- `verify_lsp_nav_innermost_expr_strict_order_full_usize`

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨 6 条定理均为 `proved (model, unbounded)`；Kani 轨为 `validated (bounded Rust)`。
- 不引入任何外部 Cargo 依赖；Lean 4 工程 `formal/parser/f6_lsp_navigation_extras/` 仅依赖 Lean 4 核心库（零 Mathlib）。
- 不修改任何折叠区域或类型跳转结果。

## 3. 验收清单

- [x] `formal/parser/f6_lsp_navigation_extras/F6LspNavigationExtras.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6LspNavigationExtras.lean`（6 条定理：6 `unbounded`，零 `sorry`、零警告）；`#print axioms` 实测：`regionFoldEndLine_none_iff`、`stepCommentRun_nonAdjacent_flushes` 与 `shouldReplaceInnermost_irrefl` 仅依赖 `[propext]`，`stepCommentRun_extend_adjacent` 与 `shouldReplaceInnermost_trans` 仅依赖 `[propext, Quot.sound]`，`regionFoldEndLine_bounds` 仅依赖 `[propext, Classical.choice, Quot.sound]`
- [x] `crates/lang-lsp/src/navigation_extras_kernel_tests.rs` 与 `lang-lsp` 全量单测、`cargo clippy -p lang-lsp --all-targets -- -D warnings`、`cargo fmt --check` 及本机 Kani 0.68.0 验证通过
- [x] 已接入 `parser-formal-f6.yml`，双轨本地验证通过并随本批归档至 `docs/archive/specs/`

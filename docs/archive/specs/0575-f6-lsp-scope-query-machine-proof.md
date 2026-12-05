# SPEC-0575：F6 第七十三片 `lang-lsp/scope_query` 表达式最佳候选严格偏序、边界守卫与尖括号反向步进双轨证明

> **性质**：交付合同 · **状态**：done · **读取时机**：实施或验收 F6 第七十三片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | done |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 6 / `lang-lsp` 形式化验证 F6 第七十三片 |
| 前置 Spec | [SPEC-0574](0574-f6-lsp-symbols-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0574](0574-f6-lsp-symbols-machine-proof.md) 推进轨道 B，对 `crates/lang-lsp/src/scope_query.rs` 的空白替换边界检查、闭区间偏移包含、`expression_type_ending_at` 最佳候选比较序、泛型尖括号反向深度步进与局部可见符号种类过滤提取零堆分配共享纯内核 `crates/lang-lsp/src/scope_query_kernel.rs`，补齐双轨机器证明（累计至 73 片 / 444 条 Lean 4 定理 / 212 个 Kani harness）。不改变任何现有补全或签名帮助作用域查询行为。

### 1.1 证明对象与源码对应

- `should_replace_best_expr`（`scope_query_kernel.rs` ↔ `expression_type_ending_at`）：
  - **定理 1（`bestExpr_irrefl`，`unbounded`）**：在任意已有 `(exact, len)` 上非自反。
  - **定理 2（`bestExpr_trans`，`unbounded`）**：传递性（与非自反共同构成严格偏序）。
  - **定理 3（`bestExpr_exact_precedence`，`unbounded`）**：`exactStart = true` 无论跨度长度均严格优于 `false`。
- `replace_span_bounds_valid` 与 `span_contains_offset`：
  - **定理 4（`validBounds_and_contains_le_textLen`，`unbounded`）**：合法切片边界与闭区间包含共同保证 `offset ≤ textLen`。
- `step_angle_brackets_backwards`（`scope_query_kernel.rs` ↔ `skip_angle_brackets_backwards`）：
  - **定理 5（`stepAngleBrackets_cancel`，`unbounded`）**：反向遇到 `>` 再遇到 `<` 对任意深度 `d` 精确抵消。
  - **定理 6（`stepAngleBrackets_disallowed_none`，`unbounded`）**：非法 token 恒返回 `none` 终止扫描。

### 1.2 Kani 有界验证（直接生产 Rust 共享内核）

在 `crates/lang-lsp/src/scope_query_kernel_kani.rs` 提供 3 个零堆分配 harness：
- `verify_lsp_scope_query_best_expr_strict_order_full_usize`
- `verify_lsp_scope_query_bounds_and_contains_full_usize`
- `verify_lsp_scope_query_angle_step_cancel_and_reject`

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨 6 条定理均为 `proved (model, unbounded)`；Kani 轨为 `validated (bounded Rust)`。
- 不引入任何外部 Cargo 依赖；Lean 4 工程 `formal/parser/f6_lsp_scope_query/` 仅依赖 Lean 4 核心库（零 Mathlib）。
- 不修改任何作用域查询或错误恢复行为。

## 3. 验收清单

- [x] `formal/parser/f6_lsp_scope_query/F6LspScopeQuery.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6LspScopeQuery.lean`（6 条定理：6 `unbounded`，零 `sorry`、零警告）；`#print axioms` 实测：`stepAngleBrackets_disallowed_none` 零公理依赖，`bestExpr_irrefl`、`bestExpr_exact_precedence` 与 `stepAngleBrackets_cancel` 仅依赖 `[propext]`，`bestExpr_trans` 与 `validBounds_and_contains_le_textLen` 仅依赖 `[propext, Quot.sound]`
- [x] `crates/lang-lsp/src/scope_query_kernel_tests.rs` 与 `lang-lsp` 全量单测、`cargo clippy -p lang-lsp --all-targets -- -D warnings`、`cargo fmt --check` 及本机 Kani 0.68.0 验证通过
- [x] 已接入 `parser-formal-f6.yml` 并经 PR 远端主 CI 与 F6 双轨作业验收合入 `main@928cd465` 归档

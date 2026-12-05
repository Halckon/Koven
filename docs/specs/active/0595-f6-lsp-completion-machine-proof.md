# SPEC-0595：F6 `lang-lsp/completion` Snippet 插入决策、成员与顶层可见性门禁及补全种类映射双轨证明

> **性质**：交付合同 · **状态**：in-progress · **读取时机**：实施或验收 `lang-lsp/completion` 局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 6 / `lang-lsp` 形式化验证（轨道 B 收尾批） |
| 前置 Spec | [SPEC-0594](0594-f6-lsp-ide-features-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0594](0594-f6-lsp-ide-features-machine-proof.md) 推进轨道 B 收尾，对 `crates/lang-lsp/src/completion.rs` 的 Snippet 插入判定、成员与顶层可见性门禁、同包排序权重及 `FrontSymbolKind → CompletionItemKind` 投影提取零堆分配共享纯内核 `crates/lang-lsp/src/completion_kernel.rs`，补齐 Lean 4 + Kani 双轨机器证明（新增 6 条 Lean 4 定理 + 3 个 Kani harness）。不改变任何现有代码补全行为。

### 1.1 证明对象与源码对应

- `classify_completion_snippet`（`completion_kernel.rs` ↔ `completions_at_with_options`）：
  - **定理 1（`classifySnippet_existingInsert_plain`，`complete finite domain`）**：已有 `insert_text` 时恒保持原文不改写。
  - **定理 2（`classifySnippet_nonCallable_plain`，`complete finite domain`）**：非函数/方法种类永不生成 Snippet。
  - **定理 3（`classifySnippet_callable_partition`，`complete finite domain`）**：函数/方法且无 `insert_text` 时按 `emptyParams` 精确划分为 `EmptyParens` 与 `PlaceholderArg`。
- `member_accessible` / `top_level_accessible`：
  - **定理 4（`visibility_gates_agree`，`complete finite domain`）**：两套可见性门禁在所有 `(sameScope, Visibility)` 组合上完全一致。
- `map_completion_kind`：
  - **定理 5（`mapCompletionKind_locals_to_variable`，`complete finite domain`）**：4 类局部值/参数绑定统一映射到 `VARIABLE`。
  - **定理 6（`mapCompletionKind_surjective`，`complete finite domain`）**：对 8 个建模 `CompletionKind` 满射。

### 1.2 Kani 有界验证（直接生产 Rust 共享内核）

在 `crates/lang-lsp/src/completion_kernel_kani.rs` 提供 3 个零堆分配 harness：
- `verify_lsp_completion_snippet_decision_exhaustive`
- `verify_lsp_completion_visibility_and_rank_exhaustive`
- `verify_lsp_completion_kind_projection_exhaustive`

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨 6 条定理均为 `proved (model, complete finite domain)`；Kani 轨为 `validated (bounded Rust)`。
- 不引入任何外部 Cargo 依赖；Lean 4 工程 `formal/parser/f6_lsp_completion/` 仅依赖 Lean 4 核心库（零 Mathlib）。
- 不修改任何 LSP 补全候选内容或排序行为。

## 3. 验收清单

- [x] `formal/parser/f6_lsp_completion/F6LspCompletion.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6LspCompletion.lean`（6 条定理：6 `complete finite domain`，零 `sorry`、零警告）；`#print axioms` 实测：全部 6 条定理零公理依赖
- [x] `crates/lang-lsp/src/completion_kernel_tests.rs` 与 `lang-lsp` 全量单测、`cargo clippy -p lang-lsp --all-targets -- -D warnings`、`cargo fmt --check` 及本机 Kani 0.68.0 验证通过
- [x] 已接入 `parser-formal-f6.yml`，双轨本地验证通过并随本批归档至 `docs/archive/specs/`

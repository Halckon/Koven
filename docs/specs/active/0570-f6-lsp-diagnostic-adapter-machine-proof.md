# SPEC-0570：F6 第六十八片 `lang-lsp/diagnostic_adapter` 严重度双射、源码片段准入与关联标签路由双轨证明

> **性质**：交付合同 · **状态**：in-progress · **读取时机**：实施或验收 F6 第六十八片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 6 / `lang-lsp` 形式化验证 F6 第六十八片 |
| 前置 Spec | [SPEC-0569](0569-f6-lsp-rename-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0569](0569-f6-lsp-rename-machine-proof.md) 推进轨道 B，对 `crates/lang-lsp/src/diagnostic_adapter.rs` 的诊断严重度双射映射、单行源码片段准入（`1..=60` 且无换行）与关联标签三路路由提取零堆分配共享纯内核 `crates/lang-lsp/src/diagnostic_adapter_kernel.rs`，补齐双轨机器证明（累计至 68 片 / 414 条 Lean 4 定理 / 197 个 Kani harness）。不改变任何现有 LSP 诊断输出。

### 1.1 证明对象与源码对应

- `map_severity`（`diagnostic_adapter_kernel.rs` ↔ `diagnostic_adapter.rs`）：
  - **定理 1（`mapSeverity_injective`，`complete finite domain`）**：单射性。
  - **定理 2（`mapSeverity_surjective`，`complete finite domain`）**：满射性（与定理 1 构成双射）。
- `snippet_eligible`：
  - **定理 3（`snippetEligible_iff`，`unbounded`）**：`snippetEligible len hasNewline ↔ 1 ≤ len ∧ len ≤ 60 ∧ hasNewline = false`。
  - **定理 4（`snippetEligible_rejects_empty_and_newline`，`unbounded`）**：空串或含换行符恒拒绝。
- `classify_related_label_route`：
  - **定理 5（`relatedLabelRoute_uri_precedence`，`complete finite domain`）**：`has_uri = true` 严格优先于 `is_embedded` 并返回 `RelatedLocation`。
  - **定理 6（`relatedLabelRoute_missingUri_partition`，`complete finite domain`）**：`has_uri = false` 时按 `is_embedded` 精确划分为 `FallbackNote` 与 `UnknownSource`。

### 1.2 Kani 有界验证（直接生产 Rust 共享内核）

在 `crates/lang-lsp/src/diagnostic_adapter_kernel_kani.rs` 提供 3 个零堆分配 harness：
- `verify_lsp_diagnostic_map_severity_bijection`
- `verify_lsp_diagnostic_snippet_eligible_full_usize`
- `verify_lsp_diagnostic_related_label_route_exhaustive`

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨 2 条定理为 `proved (model, unbounded)`、4 条定理为 `proved (model, complete finite domain)`；Kani 轨为 `validated (bounded Rust)`。
- 不引入任何外部 Cargo 依赖；Lean 4 工程 `formal/parser/f6_lsp_diagnostic_adapter/` 仅依赖 Lean 4 核心库（零 Mathlib）。
- 不修改任何 LSP 诊断文本、严重度或关联信息路由行为。

## 3. 验收清单

- [x] `formal/parser/f6_lsp_diagnostic_adapter/F6LspDiagnosticAdapter.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6LspDiagnosticAdapter.lean`（6 条定理：2 `unbounded` + 4 `complete finite domain`，零 `sorry`、零警告）；`#print axioms` 实测：`mapSeverity_injective`、`mapSeverity_surjective`、`relatedLabelRoute_uri_precedence` 与 `relatedLabelRoute_missingUri_partition` 零公理依赖，`snippetEligible_iff` 仅依赖 `[propext, Quot.sound]`，`snippetEligible_rejects_empty_and_newline` 仅依赖 `[propext]`
- [x] `crates/lang-lsp/src/diagnostic_adapter_kernel_tests.rs` 与 `lang-lsp` 全量单测、`cargo clippy -p lang-lsp --all-targets -- -D warnings`、`cargo fmt --check` 及本机 Kani 0.68.0 验证通过
- [ ] 接入 `parser-formal-f6.yml`（68 片 / 414 定理 / 197 harness），待 PR 远端主 CI 与 F6 双轨作业实跑验收后归档

# SPEC-0597：F6 `lang-lsp/server` 同步模式能力、全量变更守卫、单元通知路由与定义响应形态双轨证明

> **性质**：交付合同 · **状态**：in-progress · **读取时机**：实施或验收 `lang-lsp/server` 局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 6 / `lang-lsp` 形式化验证（轨道 B 收尾片） |
| 前置 Spec | [SPEC-0596](0596-f6-lsp-unit-session-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0596](0596-f6-lsp-unit-session-machine-proof.md) 完成轨道 B（`lang-lsp`）剩余内核收口，对 `crates/lang-lsp/src/server.rs` 的文档同步模式选择、非增量单次全量 `didChange` 校验、`SessionState::Unit` 通知回退路由以及 `textDocument/definition` 响应形态归类提取零堆分配共享纯内核 `crates/lang-lsp/src/server_kernel.rs`，补齐 Lean 4 + Kani 双轨机器证明（新增 6 条 Lean 4 定理 + 3 个 Kani harness）。不改变任何现有 LSP 协议能力声明或分发行为。

### 1.1 证明对象与源码对应

- `is_valid_single_full_change`（`server_kernel.rs` ↔ `handle_*_notification_with_options`）：
  - **定理 1（`isValidSingleFullChange_iff`，`unbounded`）**：通过当且仅当 `count = 1 ∧ !hasRange ∧ !hasRangeLen`。
- `route_unit_notification`（`server_kernel.rs` ↔ `handle_notification`）：
  - **定理 2（`routeUnitNotification_default_session`，`complete finite domain`）**：默认模式（`workspaceManifest = false`）恒路由到 `SessionUnit`（保留 ADR-0021 合同）。
  - **定理 3（`routeUnitNotification_fallback_iff`，`complete finite domain`）**：仅当 `workspaceManifest ∧ hasDocUri ∧ !inSession` 时走单文档回退。
- `classify_definition_response`（`server_kernel.rs` ↔ `definition_response`）：
  - **定理 4（`classifyDefResponse_empty_iff`，`unbounded`）**：`Empty ↔ n = 0`。
  - **定理 5（`classifyDefResponse_scalar_iff`，`unbounded`）**：`Scalar ↔ n = 1`。
  - **定理 6（`classifyDefResponse_array_iff`，`unbounded`）**：`Array ↔ 2 ≤ n`。

### 1.2 Kani 有界验证（直接生产 Rust 共享内核）

在 `crates/lang-lsp/src/server_kernel_kani.rs` 提供 3 个零堆分配 harness：
- `verify_lsp_server_sync_kind_and_full_change_guard`
- `verify_lsp_server_unit_notification_route_exhaustive`
- `verify_lsp_server_definition_response_shape_full_usize`

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨 4 条定理为 `proved (model, unbounded)`、2 条定理为 `proved (model, complete finite domain)`；Kani 轨为 `validated (bounded Rust)`。
- 不引入任何外部 Cargo 依赖；Lean 4 工程 `formal/parser/f6_lsp_server/` 仅依赖 Lean 4 核心库（零 Mathlib）。
- 不修改任何 LSP 请求/通知协议语义。

## 3. 验收清单

- [x] `formal/parser/f6_lsp_server/F6LspServer.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6LspServer.lean`（6 条定理：4 `unbounded` + 2 `complete finite domain`，零 `sorry`、零警告）；`#print axioms` 实测：`routeUnitNotification_default_session` 与 `routeUnitNotification_fallback_iff` 零公理依赖，`isValidSingleFullChange_iff` 与 `classifyDefResponse_empty_iff` 仅依赖 `[propext]`，`classifyDefResponse_array_iff` 仅依赖 `[propext, Quot.sound]`，`classifyDefResponse_scalar_iff` 仅依赖 `[propext, Classical.choice, Quot.sound]`
- [x] `crates/lang-lsp/src/server_kernel_tests.rs` 与 `server::tests`、`cargo clippy -p lang-lsp --all-targets -- -D warnings`、`cargo fmt --check` 及本机 Kani 0.68.0 验证通过
- [x] 已接入 `parser-formal-f6.yml`，双轨本地验证通过并随本批归档至 `docs/archive/specs/`

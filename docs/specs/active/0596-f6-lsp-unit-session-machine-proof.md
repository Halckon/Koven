# SPEC-0596：F6 `lang-lsp/unit_session` Overlay 生命周期门禁与已关闭文档磁盘新鲜度路由双轨证明

> **性质**：交付合同 · **状态**：in-progress · **读取时机**：实施或验收 `lang-lsp/unit_session` 局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 6 / `lang-lsp` 形式化验证（轨道 B 收尾批） |
| 前置 Spec | [SPEC-0595](0595-f6-lsp-completion-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0595](0595-f6-lsp-completion-machine-proof.md) 推进轨道 B 收尾，对 `crates/lang-lsp/src/unit_session.rs` 的 overlay `didOpen`/`didChange` 协议门禁（未知 URI 优先级、严格递增版本号）以及 `is_closed_document_fresh` 的四路磁盘新鲜度决策树提取零堆分配共享纯内核 `crates/lang-lsp/src/unit_session_kernel.rs`，补齐 Lean 4 + Kani 双轨机器证明（新增 6 条 Lean 4 定理 + 3 个 Kani harness）。不改变任何现有 `UnitSession` 生命周期或协议错误行为。

### 1.1 证明对象与源码对应

- `check_overlay_open`（`unit_session_kernel.rs` ↔ `prepare_open`）：
  - **定理 1（`checkOverlayOpen_unknown_precedence`，`complete finite domain`）**：未知 URI 严格优先于重复打开错误。
- `check_overlay_change`（`unit_session_kernel.rs` ↔ `prepare_change`）：
  - **定理 2（`checkOverlayChange_unopened`，`unbounded`）**：未打开 URI 恒返回 `Unopened`。
  - **定理 3（`checkOverlayChange_ok_iff`，`unbounded`）**：已打开 URI 变更通过当且仅当 `cur < next`。
  - **定理 4（`checkOverlayChange_same_version_rejected`，`unbounded`）**：相同版本号恒拒绝为 `NonIncreasingVersion`。
- `classify_closed_doc_freshness`（`unit_session_kernel.rs` ↔ `is_closed_document_fresh`）：
  - **定理 5（`classifyFreshness_overlay_precedence`，`complete finite domain`）**：存在活跃 overlay 时恒短路为 `OpenOverlayFresh`。
  - **定理 6（`classifyFreshness_diskBacked_noPath_stale`，`complete finite domain`）**：已关闭的磁盘背书 URI 缺少本地路径时恒判为 `MissingDiskPathStale`。

### 1.2 Kani 有界验证（直接生产 Rust 共享内核）

在 `crates/lang-lsp/src/unit_session_kernel_kani.rs` 提供 3 个零堆分配 harness：
- `verify_lsp_unit_session_overlay_open_precedence`
- `verify_lsp_unit_session_overlay_change_full_i32`
- `verify_lsp_unit_session_closed_doc_freshness_exhaustive`

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨 3 条定理为 `proved (model, unbounded)`、3 条定理为 `proved (model, complete finite domain)`；Kani 轨为 `validated (bounded Rust)`。
- 不引入任何外部 Cargo 依赖；Lean 4 工程 `formal/parser/f6_lsp_unit_session/` 仅依赖 Lean 4 核心库（零 Mathlib）。
- 不修改任何多文件会话状态机或错误消息格式。

## 3. 验收清单

- [x] `formal/parser/f6_lsp_unit_session/F6LspUnitSession.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6LspUnitSession.lean`（6 条定理：3 `unbounded` + 3 `complete finite domain`，零 `sorry`、零警告）；`#print axioms` 实测：`checkOverlayOpen_unknown_precedence`、`checkOverlayChange_unopened`、`classifyFreshness_overlay_precedence` 与 `classifyFreshness_diskBacked_noPath_stale` 零公理依赖，`checkOverlayChange_same_version_rejected` 仅依赖 `[propext]`，`checkOverlayChange_ok_iff` 仅依赖 `[propext, Quot.sound]`
- [x] `crates/lang-lsp/src/unit_session_kernel_tests.rs` 与 `unit_session::tests`、`cargo clippy -p lang-lsp --all-targets -- -D warnings`、`cargo fmt --check` 及本机 Kani 0.68.0 验证通过
- [x] 已接入 `parser-formal-f6.yml`，双轨本地验证通过并随本批归档至 `docs/archive/specs/`

# SPEC-0594：F6 `lang-lsp/ide_features` 范围包含端点、类型格式化深度截断与声明头扫描状态机双轨证明

> **性质**：交付合同 · **状态**：in-progress · **读取时机**：实施或验收 `lang-lsp/ide_features` 局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 6 / `lang-lsp` 形式化验证（轨道 B 剩余内核批） |
| 前置 Spec | [SPEC-0593](0593-f6-lsp-navigation-extras-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0593](0593-f6-lsp-navigation-extras-machine-proof.md) 推进轨道 B，对 `crates/lang-lsp/src/ide_features.rs` 的 Inlay Hint 闭区间位置包含、类型格式化深度截断（`depth > 16`）以及 `extract_declaration_header` 嵌套括号/尖括号感知扫描状态机提取零堆分配共享纯内核 `crates/lang-lsp/src/ide_features_kernel.rs`，补齐 Lean 4 + Kani 双轨机器证明（新增 6 条 Lean 4 定理 + 3 个 Kani harness）。不改变任何现有 Hover / Inlay Hint / PrepareRename 输出。

### 1.1 证明对象与源码对应

- `position_in_range_coords`（`ide_features_kernel.rs` ↔ `position_in_range`）：
  - **定理 1（`posInRange_endpoints`，`unbounded`）**：任意良构区间（`start ≤ stop`）同时包含左右两端点。
  - **定理 2（`posInRange_inverted_empty`，`unbounded`）**：倒置区间（`stop < start`）不包含任何位置。
- `type_format_depth_exceeded`（`ide_features_kernel.rs` ↔ `format_unit_type_depth`）：
  - **定理 3（`typeFormatDepthExceeded_iff`，`unbounded`）**：截断触发当且仅当 `17 ≤ depth`。
- `step_decl_header_scan`（`ide_features_kernel.rs` ↔ `extract_declaration_header`）：
  - **定理 4（`stepDeclHeader_nested_never_stops`，`unbounded`）**：任意嵌套括号/尖括号状态下（`atTopLevel = false`）永不截断。
  - **定理 5（`stepDeclHeader_equal_partition`，`unbounded`）**：顶层 `=` 截断非值声明（`fun`/`class` 等）而放行值声明（`val`/`var`/`const`/`typealias`）。
  - **定理 6（`stepDeclHeader_newline_partition`，`unbounded`）**：顶层换行截断值声明而放行非值声明。

### 1.2 Kani 有界验证（直接生产 Rust 共享内核）

在 `crates/lang-lsp/src/ide_features_kernel_kani.rs` 提供 3 个零堆分配 harness：
- `verify_lsp_ide_position_in_range_endpoints_and_inverted`
- `verify_lsp_ide_type_format_depth_guard_full_usize`
- `verify_lsp_ide_decl_header_scan_nested_never_stops`

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨 6 条定理均为 `proved (model, unbounded)`；Kani 轨为 `validated (bounded Rust)`。
- 不引入任何外部 Cargo 依赖；Lean 4 工程 `formal/parser/f6_lsp_ide_features/` 仅依赖 Lean 4 核心库（零 Mathlib）。
- 不修改任何 Hover / Inlay Hints 文本或位置输出。

## 3. 验收清单

- [x] `formal/parser/f6_lsp_ide_features/F6LspIdeFeatures.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6LspIdeFeatures.lean`（6 条定理：6 `unbounded`，零 `sorry`、零警告）；`#print axioms` 实测：`posInRange_endpoints`、`stepDeclHeader_nested_never_stops`、`stepDeclHeader_equal_partition` 与 `stepDeclHeader_newline_partition` 仅依赖 `[propext]`，`posInRange_inverted_empty` 与 `typeFormatDepthExceeded_iff` 仅依赖 `[propext, Classical.choice, Quot.sound]`
- [x] `crates/lang-lsp/src/ide_features_kernel_tests.rs` 与 `lang-lsp` 全量单测、`cargo clippy -p lang-lsp --all-targets -- -D warnings`、`cargo fmt --check` 及本机 Kani 0.68.0 验证通过
- [x] 已接入 `parser-formal-f6.yml`，双轨本地验证通过并随本批归档至 `docs/archive/specs/`

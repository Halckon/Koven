# SPEC-0569：F6 第六十七片 `lang-lsp/rename` 偏移平移短路、编辑区间非重叠与切片边界双轨证明

> **性质**：交付合同 · **状态**：done · **读取时机**：实施或验收 F6 第六十七片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | done |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 6 / `lang-lsp` 形式化验证 F6 第六十七片 |
| 前置 Spec | [SPEC-0568](0568-f6-lsp-semantic-tokens-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0568](0568-f6-lsp-semantic-tokens-machine-proof.md) 推进轨道 B，对 `crates/lang-lsp/src/rename.rs` 的有序编辑偏移平移、非重叠区间校验与切片边界检查提取零堆分配共享纯内核 `crates/lang-lsp/src/rename_kernel.rs`，补齐双轨机器证明（累计至 67 片 / 408 条 Lean 4 定理 / 194 个 Kani harness）。不改变任何现有 LSP 重命名行为。

### 1.1 证明对象与源码对应

- `shift_offset`（`rename_kernel.rs` ↔ `rename.rs`）：
  - **定理 1（`shiftOffset_nil`，`unbounded`）**：空编辑列表为恒等映射。
  - **定理 2（`shiftOffset_after_shortCircuit`，`unbounded`）**：首条编辑严格位于 `offset` 之后时立即短路返回 `offset`，不受后续编辑影响。
  - **定理 3（`shiftOffset_inside_first`，`unbounded`）**：`offset` 落入首条编辑 `[s, e)` 内部时立即映射到 `s + newLen`。
  - **定理 4（`shiftOffset_single_after`，`unbounded`）**：单条编辑位于 `offset` 之前时精确满足 `offset - (e - s) + newLen`。
- `edit_span_valid` 与 `span_slice_in_bounds`：
  - **定理 5（`editSpanValid_implies_sliceBounds`，`unbounded`）**：通过 `edit_span_valid` 同时保证 `[start, end]` 与 `[cursor, start]` 均满足切片越界安全。
  - **定理 6（`spanSliceInBounds_iff`，`unbounded`）**：`span_slice_in_bounds start end text_len ↔ start ≤ end ∧ end ≤ text_len`。

### 1.2 Kani 有界验证（直接生产 Rust 共享内核）

在 `crates/lang-lsp/src/rename_kernel_kani.rs` 提供 3 个零堆分配 harness：
- `verify_lsp_rename_shift_offset_empty_and_after_short_circuit`
- `verify_lsp_rename_shift_offset_same_length_identity_and_single_edit`
- `verify_lsp_rename_edit_and_slice_bounds_full_usize`

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨 6 条定理均为 `proved (model, unbounded)`；Kani 轨为 `validated (bounded Rust)`。
- 不引入任何外部 Cargo 依赖；Lean 4 工程 `formal/parser/f6_lsp_rename/` 仅依赖 Lean 4 核心库（零 Mathlib）。
- 不修改任何 LSP 重命名行为或绑定不变性验证逻辑。

## 3. 验收清单

- [x] `formal/parser/f6_lsp_rename/F6LspRename.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6LspRename.lean`（6 条定理：6 `unbounded`，零 `sorry`、零警告）；`#print axioms` 实测：`shiftOffset_nil` 与 `spanSliceInBounds_iff` 仅依赖 `[propext]`，`shiftOffset_after_shortCircuit`、`shiftOffset_inside_first` 与 `shiftOffset_single_after` 仅依赖 `[propext, Quot.sound]`，`editSpanValid_implies_sliceBounds` 仅依赖 `[propext, Classical.choice, Quot.sound]`
- [x] `crates/lang-lsp/src/rename_kernel_tests.rs` 与 `lang-lsp` 全量单测、`cargo clippy -p lang-lsp --all-targets -- -D warnings`、`cargo fmt --check` 及本机 Kani 0.68.0 验证通过
- [x] 已接入 `parser-formal-f6.yml` 并经 PR 远端主 CI 与 F6 双轨作业验收合入 `main@928cd465` 归档

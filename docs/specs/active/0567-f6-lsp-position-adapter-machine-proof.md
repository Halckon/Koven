# SPEC-0567：F6 第六十五片 `lang-lsp/position_adapter` 行边界扫描、UTF-16 列步进与变更范围双轨证明

> **性质**：交付合同 · **状态**：in-progress · **读取时机**：实施或验收 F6 第六十五片（轨道 B `lang-lsp` 首片）局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 6 / `lang-lsp` 形式化验证 F6 第六十五片（轨道 B 首片） |
| 前置 Spec | [SPEC-0566](../../archive/specs/0566-f6-declaration-index-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0566](../../archive/specs/0566-f6-declaration-index-machine-proof.md) 收口轨道 A 后确立的「Lean 4 模型证明 + Kani 有界生产 Rust 符号验证 + 路径触发轻量 CI」双轨路线，启动轨道 B（`lang-lsp` 纯算法内核），对 `crates/lang-lsp/src/position_adapter.rs` 提取零堆分配共享纯内核 `crates/lang-lsp/src/position_adapter_kernel.rs`，补齐双轨机器证明（累计至 65 片 / 396 条 Lean 4 定理 / 188 个 Kani harness）。不改变任何现有 LSP 行为、错误变体或协议输出。

### 1.1 证明对象与源码对应

- `next_line_bounds`（`position_adapter_kernel.rs` ↔ `position_adapter.rs`）：
  - **定理 1（`scanLineBounds_bounds`，`unbounded`）**：对任意字节流与起点 `start ≤ bytes.length`，`start ≤ content_end ≤ next_start ≤ bytes.length`。
  - **定理 2（`scanLineBounds_progress_iff`，`unbounded`）**：`next_start = content_end ↔ content_end = bytes.length`（存在换行符时严格前进，保证按行推进循环终止）。
  - **定理 3（`scanLineBounds_step_le_two`，`unbounded`）**：换行符步宽 `next_start - content_end ≤ 2`（精确区分 CRLF=+2、CR/LF=+1、EOF=+0）。
- `utf16_column_step` 与 `change_byte_range_valid` / `u32_position_in_bounds`：
  - **定理 4（`utf16ColumnStep_exact_partition`，`unbounded`）**：精确三路划分（`Hit` / `SplitSurrogate` / `Advance(utf16 + len)`）。
  - **定理 5（`utf16ColumnStep_bmp_never_splits`，`unbounded`）**：BMP 字符（`char_len_utf16 = 1`）在 `utf16 ≤ target_col` 下永不触发代理对分裂。
  - **定理 6（`changeByteRangeValid_iff_le`，`unbounded`）**：`change_byte_range_valid s e ↔ s ≤ e`。

### 1.2 Kani 有界验证（直接生产 Rust 共享内核）

在 `crates/lang-lsp/src/position_adapter_kernel_kani.rs` 提供 3 个零堆分配 harness：
- `verify_lsp_next_line_bounds_len_6`（`#[kani::unwind(8)]`）
- `verify_lsp_utf16_column_step_full_usize`
- `verify_lsp_change_byte_range_and_u32_position_full_usize`

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨 6 条定理均为 `proved (model, unbounded)`；Kani 轨为 `validated (bounded Rust)`。
- 不引入任何外部 Cargo 依赖；Lean 4 工程 `formal/parser/f6_lsp_position/` 仅依赖 Lean 4 核心库（零 Mathlib）。
- 不修改任何 LSP 协议行为或公开接口。

## 3. 验收清单

- [x] `formal/parser/f6_lsp_position/F6LspPosition.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6LspPosition.lean`（6 条定理：6 `unbounded`，零 `sorry`、零警告）；`#print axioms` 实测：`scanLineBounds_bounds` 与 `scanLineBounds_progress_iff` 仅依赖 `[propext, Classical.choice, Quot.sound]`，`scanLineBounds_step_le_two`、`utf16ColumnStep_exact_partition` 与 `utf16ColumnStep_bmp_never_splits` 仅依赖 `[propext, Quot.sound]`，`changeByteRangeValid_iff_le` 仅依赖 `[propext]`
- [x] `crates/lang-lsp/src/position_adapter_kernel_tests.rs` 与 `position_adapter::tests`（4/4）、`cargo clippy -p lang-lsp --all-targets -- -D warnings`、`cargo fmt --check` 及本机 Kani 0.68.0 验证通过
- [ ] 接入 `parser-formal-f6.yml`，待 PR 远端主 CI 与 F6 双轨作业实跑验收后归档

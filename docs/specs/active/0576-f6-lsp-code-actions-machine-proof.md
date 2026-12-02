# SPEC-0576：F6 第七十四片 `lang-lsp/code_actions` 区间重叠代数、头部导入插入偏移与未使用导入整行删除边界双轨证明

> **性质**：交付合同 · **状态**：in-progress · **读取时机**：实施或验收 F6 第七十四片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 6 / `lang-lsp` 形式化验证 F6 第七十四片 |
| 前置 Spec | [SPEC-0575](0575-f6-lsp-scope-query-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0575](0575-f6-lsp-scope-query-machine-proof.md) 推进轨道 B，对 `crates/lang-lsp/src/code_actions.rs` 的区间重叠判定、头部（`package` / `import`）结束后的导入插入字节偏移扫描与未使用导入整行删除结束字节扫描提取零堆分配共享纯内核 `crates/lang-lsp/src/code_actions_kernel.rs`，补齐双轨机器证明（累计至 74 片 / 450 条 Lean 4 定理 / 215 个 Kani harness）。不改变任何现有 QuickFix / Refactor 输出。

### 1.1 证明对象与源码对应

- `ranges_overlap_coords`（`code_actions_kernel.rs` ↔ `ranges_overlap`）：
  - **定理 1（`rangesOverlap_symm`，`unbounded`）**：对任意坐标对满足对称性。
  - **定理 2（`rangesOverlap_refl`，`unbounded`）**：任意良构区间（`a0 ≤ a1`）与自身重叠。
  - **定理 3（`rangesOverlap_disjoint_lt`，`unbounded`）**：严格偏序不相交（`a1 < b0`）恒返回 `false`。
- `unused_import_delete_end` / `header_insertion_offset`：
  - **定理 4（`consumeLineBreak_le_two`，`unbounded`）**：单次行尾消费步宽不超过 2 字节（CRLF=2、CR/LF=1、其余=0）。
  - **定理 5（`unusedImportConsume_le_length`，`unbounded`）**：整行删除消费字节数恒不超过剩余尾部长度（无越界）。
  - **定理 6（`unusedImportConsume_crlf_exact`，`unbounded`）**：紧随 `import` 后的 CRLF 精确消费 2 字节。

### 1.2 Kani 有界验证（直接生产 Rust 共享内核）

在 `crates/lang-lsp/src/code_actions_kernel_kani.rs` 提供 3 个零堆分配 harness：
- `verify_lsp_code_actions_ranges_overlap_sym_and_refl`
- `verify_lsp_code_actions_header_insertion_len_6`（`#[kani::unwind(8)]`）
- `verify_lsp_code_actions_unused_import_delete_end_len_6`（`#[kani::unwind(8)]`）

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨 6 条定理均为 `proved (model, unbounded)`；Kani 轨为 `validated (bounded Rust)`。
- 不引入任何外部 Cargo 依赖；Lean 4 工程 `formal/parser/f6_lsp_code_actions/` 仅依赖 Lean 4 核心库（零 Mathlib）。
- 不修改任何 LSP CodeAction 文本编辑结果。

## 3. 验收清单

- [x] `formal/parser/f6_lsp_code_actions/F6LspCodeActions.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6LspCodeActions.lean`（6 条定理：6 `unbounded`，零 `sorry`、零警告）；`#print axioms` 实测：`rangesOverlap_symm` 与 `unusedImportConsume_crlf_exact` 零公理依赖，`rangesOverlap_disjoint_lt` 与 `consumeLineBreak_le_two` 仅依赖 `[propext]`，`rangesOverlap_refl` 与 `unusedImportConsume_le_length` 仅依赖 `[propext, Quot.sound]`
- [x] `crates/lang-lsp/src/code_actions_kernel_tests.rs` 与 `lang-lsp` 全量单测、`cargo clippy -p lang-lsp --all-targets -- -D warnings`、`cargo fmt --check` 及本机 Kani 0.68.0 验证通过
- [ ] 接入 `parser-formal-f6.yml`（74 片 / 450 定理 / 215 harness），待 PR 远端主 CI 与 F6 双轨作业实跑验收后归档

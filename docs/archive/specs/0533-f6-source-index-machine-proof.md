# SPEC-0533：F6 第三十一片 `source` 行索引、换行查询、列检查点与 UTF-16 偏移双轨证明

> **性质**：交付合同 · **状态**：done · **读取时机**：实施或验收 F6 第三十一片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | done |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 1 / Source, Lexer & Parser 形式化验证 F6 第三十一片 |
| 前置 Spec | [SPEC-0532](0532-f6-lexer-numeric-words-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0532](0532-f6-lexer-numeric-words-machine-proof.md) 确立的双轨路线，将 Phase 1 形式化验证延伸至源码位置基础设施 `crates/lang-frontend/src/source.rs`：提取行起始偏移二分索引（`line_index_for_offset`）、跨行查询（`span_has_line_break_in`）、行尾与 CRLF 内容边界（`line_end_for` / `line_content_end`）、UTF-16 列步进与代理对中点检出（`step_utf16_column` / `finish_utf16_column`）及长行列检查点选择（`select_checkpoint_before_offset` / `select_checkpoint_before_column`）至零分配共享纯内核 `crates/lang-frontend/src/source/kernel.rs`，补齐双轨机器证明（累计至 31 片 / 192 条 Lean 4 定理 / 86 个 Kani harness）。不改变任何现有行列换算行为、诊断或公开 Rust API。

### 1.1 证明对象与源码对应

1. **行起始偏移分区与跨行查询（3 条无界定理）**：
   - `line_index_for_offset`、`span_has_line_break_in`（`crates/lang-frontend/src/source/kernel.rs`）：由 `SourceMap::checked_position` 与 `SourceMap::span_has_line_break` 直接共享。
   - **定理 1（`partitionPoint_monotone`，`unbounded`）**：对任意列表 `ls : List Nat` 与 `o1 ≤ o2`，`partitionPointLe ls o1 ≤ partitionPointLe ls o2`。
   - **定理 2（`lineIndexForOffset_bounds_and_monotone`，`unbounded`）**：对任意非空 `ls`，`lineIndexForOffset` 恒严格小于 `ls.length` 且关于偏移单调不减。
   - **定理 3（`spanHasLineBreak_iff_exists_in_range`，`unbounded`）**：对任意升序 `ls` 与区间 `[start, end_]`，`spanHasLineBreak ls start end_ = true` 当且仅当存在 `s ∈ ls` 满足 `start < s ∧ s ≤ end_`。
2. **UTF-16 列步进、代理对检出与 CRLF 边界（3 条无界定理）**：
   - `step_utf16_column`、`finish_utf16_column`、`line_content_end`（`crates/lang-frontend/src/source/kernel.rs`）：由 `SourceMap::byte_offset_utf16` 直接共享。
   - **定理 4（`utf16Step_bmp_and_surrogate_spec`，`unbounded`）**：当 `utf16 ≤ target` 时，BMP 标量（`len = 1`）永不触发 `.insideSurrogatePair`；补充平面标量（`len = 2`）触发 `.insideSurrogatePair` 当且仅当 `target = utf16 + 1`。
   - **定理 5（`utf16Scan_end_and_outOfRange_spec`，`unbounded`）**：对任意正宽度序列 `lens`，目标列等于总 UTF-16 宽度时落于 `.byte contentEnd`，严格大于总宽度时恒返回 `.outOfRange`。
   - **定理 6（`lineContentEnd_and_finishUtf16_spec`，`unbounded`）**：`lineContentEnd` 在 `crlf = true` 且 `end_ > 0` 时恰好剥离 1 字节，在 `crlf = false` 时保持原值；`finishUtf16Column` 返回 `.byte contentEnd` 当且仅当 `utf16 = target`。

### 1.2 Kani 有界验证（直接生产 Rust 共享内核）

在 `crates/lang-frontend/src/source/kernel_kani.rs` 中提供 3 个零堆分配 harness：

- `verify_line_index_and_span_line_break_len_6`（`#[kani::unwind(8)]`）：在长度 `1..=6` 的任意严格递增 `line_starts` 上符号验证 `line_index_for_offset` 的区间夹逼/单调性、`line_end_for` 边界以及 `span_has_line_break_in` 与线性扫描完全等价。
- `verify_utf16_step_and_scan_len_6`（`#[kani::unwind(8)]`）：在长度 `≤ 6` 的任意 BMP/代理对混合序列上符号验证 `step_utf16_column`、`finish_utf16_column` 与 `line_content_end`。
- `verify_checkpoint_selection_invariants_len_4`（`#[kani::unwind(6)]`）：在长度 `≤ 4` 的任意有序 `ColumnCheckpoint` 切片上符号验证 `select_checkpoint_before_offset` 与 `select_checkpoint_before_column` 始终返回不越界且不超过目标偏移/列的检查点。

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨全部 6 条定理为 `proved (model, unbounded)`；Kani 轨为 `validated (bounded Rust)`。
- 不引入任何外部 Cargo 依赖；Lean 4 工程 `formal/parser/f6_source_index/` 仅依赖 Lean 4 核心库（零 Mathlib）。
- 不修改现有 `SourceMap` 公开 API、错误类型或行列换算行为。

## 3. 验收清单

- [x] `formal/parser/f6_source_index/F6SourceIndex.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6SourceIndex.lean`（6 条定理均为 `unbounded`，零 `sorry`、零警告）；`#print axioms` 实测：`partitionPoint_monotone` 仅依赖 `[propext]`，`spanHasLineBreak_iff_exists_in_range`、`utf16Step_bmp_and_surrogate_spec` 与 `lineContentEnd_and_finishUtf16_spec` 仅依赖 `[propext, Quot.sound]`，`lineIndexForOffset_bounds_and_monotone` 与 `utf16Scan_end_and_outOfRange_spec` 仅依赖 `[propext, Classical.choice, Quot.sound]`
- [x] `verify_line_index_and_span_line_break_len_6`、`verify_utf16_step_and_scan_len_6` 与 `verify_checkpoint_selection_invariants_len_4` 本机 Kani 0.68.0 实跑通过（3/3 harnesses, 0 failures），`source::`（4/4，含代理对/CRLF/长行检查点生产 `SourceMap` 用例）单测、`cargo fmt --check`、`cargo clippy -p lang-frontend --all-targets -- -D warnings` 与 `scripts/check_rust_sizes.py --base e428bc5d` 通过
- [x] 接入 `parser-formal-f6.yml`（31 片 / 192 定理 / 86 harness），待 PR 远端主 CI 与 F6 双轨作业实跑验收后归档（已随既有 F6 PR 合入 `main` 并于 PR #511 批量归档）

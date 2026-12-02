# SPEC-0535：F6 第三十三片 `diagnostic` 错误码解析、单行文本校验、目录去重与排序秩双轨证明

> **性质**：交付合同 · **状态**：done · **读取时机**：实施或验收 F6 第三十三片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | done |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 1 / Diagnostic, Formatting, Source, Lexer & Parser 形式化验证 F6 第三十三片 |
| 前置 Spec | [SPEC-0534](0534-f6-formatting-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0534](0534-f6-formatting-machine-proof.md) 确立的双轨路线，完成 Phase 1 前端基础设施的最后一片 `crates/lang-frontend/src/diagnostic.rs`：提取 `Ldddd` ASCII 错误码字节解析（`parse_code_bytes`）、单行非空诊断文本字节校验（`validate_text_bytes`）、已排序目录重复项检测（`first_duplicate_in_sorted`）及确定性严重级别排序秩（`severity_sort_rank`）至零分配共享纯内核 `crates/lang-frontend/src/diagnostic/kernel.rs`，补齐双轨机器证明（累计至 33 片 / 204 条 Lean 4 定理 / 92 个 Kani harness）。不改变任何现有诊断模型、排序结果或公开 Rust API。

### 1.1 证明对象与源码对应

1. **`Ldddd` 错误码双射、单行文本划分与有序目录去重（4 条无界定理）**：
   - `parse_code_bytes`、`validate_text_bytes`、`first_duplicate_in_sorted`（`crates/lang-frontend/src/diagnostic/kernel.rs`）：由 `parse_code`、`checked_text` 与 `DiagnosticCodeCatalog::try_new` 直接共享。
   - **定理 1（`parseCodeBytes_roundtrip_and_bound`，`unbounded`）**：任意 `n < 10000` 经 `encodeCodeBytes` 与 `parseCodeBytes` 精确往返，且任意被接受的 5 字节错误码解码值恒 `< 10000`。
   - **定理 2（`parseCodeBytes_rejects_wrong_length_or_prefix`，`unbounded`）**：任意长度不为 5 或首字节不为 `'L'`（ASCII 76）的字节序列恒被 `parseCodeBytes` 拒绝。
   - **定理 3（`validateTextBytes_exact`，`unbounded`）**：`validateTextBytes` 将任意字节序列精确划分为 `.empty`（空）、`.multiline`（非空且含 LF 10 或 CR 13）与 `.valid`（非空且不含 LF/CR）三类。
   - **定理 4（`firstDuplicateInSorted_none_iff_strictlyIncreasing`，`unbounded`）**：在任意弱升序目录上，`firstDuplicateInSorted` 返回 `none` 当且仅当目录严格递增（无重复错误码）。
2. **严重级别与附加信息排序秩（2 条有限域定理）**：
   - `severity_sort_rank` 与 `DetailOrderKey` 变体序（`Label < Note < Help`）：
   - **定理 5（`severityRank_strict_order_spec`，`complete finite domain`）**：`Error` 严格先于 `Warning`，且 `severitySortRank` 为单射。
   - **定理 6（`detailKindRank_strict_total_order_spec`，`complete finite domain`）**：`Label < Note < Help` 构成严格全序且单射。

### 1.2 Kani 有界验证（直接生产 Rust 共享内核）

在 `crates/lang-frontend/src/diagnostic/kernel_kani.rs` 中提供 3 个零堆分配 harness：

- `verify_parse_code_bytes_bijection_and_rejection`：对任意 5 字节符号数组验证 `parse_code_bytes` 的精确充要条件、`n ≤ 9999` 上界与十进制位往返，以及长度 `≠ 5`（`0..=4` 与 `6`）恒拒绝。
- `verify_validate_text_bytes_and_severity_rank_len_6`（`#[kani::unwind(8)]`）：在长度 `≤ 6` 的任意字节切片上验证 `validate_text_bytes` 的三路精确划分以及 `severity_sort_rank(Error) < severity_sort_rank(Warning)`。
- `verify_first_duplicate_in_sorted_len_6`（`#[kani::unwind(8)]`）：在长度 `≤ 6` 的任意弱升序 `u16` 数组上验证 `first_duplicate_in_sorted` 与两两相等独立规范完全等价。

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨 4 条定理为 `proved (model, unbounded)`、2 条定理为 `proved (model, complete finite domain)`；Kani 轨为 `validated (bounded Rust)`。
- 不引入任何外部 Cargo 依赖；Lean 4 工程 `formal/parser/f6_diagnostic/` 仅依赖 Lean 4 核心库（零 Mathlib）。
- 不修改现有诊断格式、错误码目录或公开 Rust API。

## 3. 验收清单

- [x] `formal/parser/f6_diagnostic/F6Diagnostic.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6Diagnostic.lean`（6 条定理：4 `unbounded` + 2 `complete finite domain`，零 `sorry`、零警告）；`#print axioms` 实测：`parseCodeBytes_rejects_wrong_length_or_prefix` 仅依赖 `[propext]`，`validateTextBytes_exact` 与 `firstDuplicateInSorted_none_iff_strictlyIncreasing` 仅依赖 `[propext, Quot.sound]`，`parseCodeBytes_roundtrip_and_bound` 仅依赖 `[propext, Classical.choice, Quot.sound]`，`severityRank_strict_order_spec` 与 `detailKindRank_strict_total_order_spec` 零公理依赖
- [x] `verify_parse_code_bytes_bijection_and_rejection`、`verify_validate_text_bytes_and_severity_rank_len_6` 与 `verify_first_duplicate_in_sorted_len_6` 本机 Kani 0.68.0 实跑通过（3/3 harnesses, 0 failures），`diagnostic::`（5/5，含生产 `codes::catalog()` 全量错误码验证用例）单测、`cargo fmt --check`、`cargo clippy -p lang-frontend --all-targets -- -D warnings` 与 `scripts/check_rust_sizes.py --base e428bc5d` 通过
- [x] 接入 `parser-formal-f6.yml`（33 片 / 204 定理 / 92 harness），待 PR 远端主 CI 与 F6 双轨作业实跑验收后归档（已随既有 F6 PR 合入 `main` 并于 PR #511 批量归档）

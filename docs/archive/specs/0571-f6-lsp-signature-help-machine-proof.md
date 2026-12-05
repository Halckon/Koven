# SPEC-0571：F6 第六十九片 `lang-lsp/signature_help` 反向定界符扫描、未闭合括号恢复计数与调用前缀判定双轨证明

> **性质**：交付合同 · **状态**：done · **读取时机**：实施或验收 F6 第六十九片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | done |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 6 / `lang-lsp` 形式化验证 F6 第六十九片 |
| 前置 Spec | [SPEC-0578](0578-f6-lsp-diagnostic-adapter-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0578](0578-f6-lsp-diagnostic-adapter-machine-proof.md) 推进轨道 B，对 `crates/lang-lsp/src/signature_help.rs` 的反向定界符深度扫描、Pass 3 未闭合括号恢复计数以及成员调用分隔符/具名实参前缀判定提取零堆分配共享纯内核 `crates/lang-lsp/src/signature_help_kernel.rs`，补齐双轨机器证明（累计至 69 片 / 420 条 Lean 4 定理 / 200 个 Kani harness）。不改变任何现有 `textDocument/signatureHelp` 行为。

### 1.1 证明对象与源码对应

- `step_signature_scan`（`signature_help_kernel.rs` ↔ `signature_help_at`）：
  - **定理 1（`stepSignatureScan_foundOpenParen_iff`，`unbounded`）**：返回 `FoundOpenParen` 当且仅当 `tok = LeftParen` 且三类括号深度均为 0（`isTopLevel`）。
  - **定理 2（`stepSignatureScan_topLevelComma_exact`，`unbounded`）**：返回 `TopLevelComma` 当且仅当 `tok = Comma` 且 `isTopLevel`。
  - **定理 3（`stepSignatureScan_nonTopLevel_preserves_commas`，`unbounded`）**：任意非顶层状态下不命中 `FoundOpenParen`/`TopLevelComma` 且保持 `commaCount` 不变。
- `unclosed_paren_step`（`signature_help_kernel.rs` ↔ `recover_for_signature_help` Pass 3）：
  - **定理 4（`unclosedParenStep_left_right_cancel`，`unbounded`）**：`(` 后紧跟 `)` 对任意深度 `n` 精确抵消。
  - **定理 5（`unclosedParenStep_right_zero_saturates`，`unbounded`）**：深度 0 处 `)` 饱和保持为 0。
  - **定理 6（`unclosedParenFold_balanced_pair_preserves`，`unbounded`）**：折叠成对 `[LeftParen, RightParen]` 保持任意深度 `n` 不变。

### 1.2 Kani 有界验证（直接生产 Rust 共享内核）

在 `crates/lang-lsp/src/signature_help_kernel_kani.rs` 提供 3 个零堆分配 harness：
- `verify_lsp_signature_scan_step_top_level_and_nested`
- `verify_lsp_unclosed_paren_step_cancel_and_saturate`
- `verify_lsp_signature_dot_separator_and_named_arg_prefix`

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨 6 条定理均为 `proved (model, unbounded)`；Kani 轨为 `validated (bounded Rust)`。
- 不引入任何外部 Cargo 依赖；Lean 4 工程 `formal/parser/f6_lsp_signature_help/` 仅依赖 Lean 4 核心库（零 Mathlib）。
- 不修改任何 LSP 签名提示、泛型参数跳过或恢复策略行为。

## 3. 验收清单

- [x] `formal/parser/f6_lsp_signature_help/F6LspSignatureHelp.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6LspSignatureHelp.lean`（6 条定理：6 `unbounded`，零 `sorry`、零警告）；`#print axioms` 实测：`unclosedParenStep_right_zero_saturates` 零公理依赖，其余 5 条定理仅依赖 `[propext]`
- [x] `crates/lang-lsp/src/signature_help_kernel_tests.rs` 与 `lang-lsp` 全量单测、`cargo clippy -p lang-lsp --all-targets -- -D warnings`、`cargo fmt --check` 及本机 Kani 0.68.0 验证通过
- [x] 已接入 `parser-formal-f6.yml` 并经 PR 远端主 CI 与 F6 双轨作业验收合入 `main@928cd465` 归档

# SPEC-0584：F6 `lang-cli-kernel/diagnostic_escape` 源码名单行转义长度上下界与严重度标签双轨证明

> **性质**：交付合同 · **状态**：done · **读取时机**：实施或验收 `lang-cli-kernel/diagnostic_escape` 局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | done |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 6 / `lang-cli-kernel` 形式化验证（轨道 C 第二片） |
| 前置 Spec | [SPEC-0583](0583-f6-cli-args-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0583](0583-f6-cli-args-machine-proof.md) 推进轨道 C，对 `crates/lang-cli/src/diagnostic_renderer.rs` 的 source 名称单行转义（`\`、`
`、`
`）与精确预计算输出长度、严重度标签抽离至 `crates/lang-cli-kernel/src/diagnostic_escape.rs`，补齐 Lean 4 + Kani 双轨机器证明（新增 6 条 Lean 4 定理 + 3 个 Kani harness）。不改变任何现有诊断文本格式。

### 1.1 证明对象与源码对应

- `escaped_source_name_byte_len` / `escape_source_name`（`lang-cli-kernel::diagnostic_escape` ↔ `diagnostic_renderer.rs`）：
  - **定理 1（`escapedLen_ge_length`，`unbounded`）**：转义后长度恒满足 `xs.length ≤ escapedLen xs`。
  - **定理 2（`escapedLen_le_twice_length`，`unbounded`）**：转义后长度恒不超过 `2 * xs.length`。
  - **定理 3（`escapedLen_append`，`unbounded`）**：对列表拼接满足可加性 `escapedLen (xs ++ ys) = escapedLen xs + escapedLen ys`。
  - **定理 4（`escapedLen_eq_length_iff_noSpecial`，`unbounded`）**：转义后长度等于原长度当且仅当不含特殊字符（`\` / `
` / `
`）。
  - **定理 5（`escapedLen_nil`，`unbounded`）**：空输入转义长度为 `0`。
- `severity_label`：
  - **定理 6（`severityLabel_injective`，`complete finite domain`）**：`"error"` / `"warning"` 映射单射。

### 1.2 Kani 有界验证（零 LLVM 子 crate 直接验证）

在 `crates/lang-cli-kernel/src/diagnostic_escape_kani.rs` 提供 3 个 harness：
- `verify_cli_diagnostic_escape_char_partition`
- `verify_cli_diagnostic_escape_byte_len_bounds_len_6`（`#[kani::unwind(8)]`）
- `verify_cli_diagnostic_severity_label`

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨 5 条定理为 `proved (model, unbounded)`、1 条定理为 `proved (model, complete finite domain)`；Kani 轨为 `validated (bounded Rust)`。
- 不引入任何外部 Cargo 依赖；Lean 4 工程 `formal/parser/f6_cli_diagnostic_escape/` 零 Mathlib。
- 不修改任何诊断输出文本或排序规则。

## 3. 验收清单

- [x] `formal/parser/f6_cli_diagnostic_escape/F6CliDiagnosticEscape.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6CliDiagnosticEscape.lean`（6 条定理：5 `unbounded` + 1 `complete finite domain`，零 `sorry`、零警告）；`#print axioms` 实测：`escapedLen_nil` 与 `severityLabel_injective` 零公理依赖，`escapedLen_append` 仅依赖 `[propext]`，`escapedLen_ge_length`、`escapedLen_le_twice_length` 与 `escapedLen_eq_length_iff_noSpecial` 仅依赖 `[propext, Quot.sound]`
- [x] `crates/lang-cli-kernel` 全量单测、`cargo clippy -p lang-cli-kernel --all-targets -- -D warnings`、`cargo fmt --check` 及本机 Kani 0.68.0 验证通过
- [x] 已接入 `parser-formal-f6.yml` 并经 PR 远端主 CI 与 F6 双轨作业验收合入 `main@928cd465` 归档

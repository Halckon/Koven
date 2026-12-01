# SPEC-0534：F6 第三十二片 `formatting` 保守格式化分隔符栈、缩进与水平空白规则双轨证明

> **性质**：交付合同 · **状态**：done · **读取时机**：实施或验收 F6 第三十二片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | done |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 1 / Formatting, Source, Lexer & Parser 形式化验证 F6 第三十二片 |
| 前置 Spec | [SPEC-0533](0533-f6-source-index-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0533](0533-f6-source-index-machine-proof.md) 确立的双轨路线，将 Phase 1 形式化验证延伸至保守源码格式化器 `crates/lang-frontend/src/formatting.rs`：提取分隔符开闭分类与配对动作（`is_opening` / `is_closing` / `delimiters_match` / `classify_delimiter_action`）、行首闭合缩进计算（`indent_for_top`）以及 5 级优先级的水平空白决策内核（`space_between_tokens`、`space_before_comment_after_token`、`is_unary_plus_or_minus`、`is_contextual_spacing`、`is_operator`、`is_string_join`、`is_postfix_open`）至零分配共享纯内核 `crates/lang-frontend/src/formatting/kernel.rs`，补齐双轨机器证明（累计至 32 片 / 198 条 Lean 4 定理 / 89 个 Kani harness）。不改变任何现有格式化输出、幂等性或公开 Rust API。

### 1.1 证明对象与源码对应

1. **分隔符栈平衡、错配 fail-closed 与缩进边界（3 条无界定理）**：
   - `classify_delimiter_action`、`delimiters_match`、`indent_for_top`（`crates/lang-frontend/src/formatting/kernel.rs`）：由 `Formatter::update_delimiters` 与 `Formatter::indent_for` 直接共享。
   - **定理 1（`delimiterStack_push_pop_balanced`，`unbounded`）**：压入任意开分隔符 `d`、运行保持 `d :: stack` 不变的任意内部 token 序列并闭合 `d` 后，精确恢复外层 `stack`。
   - **定理 2（`delimiterStack_close_mismatch_or_empty_fails`，`unbounded`）**：空栈遇到闭合分隔符或闭合符与栈顶不匹配时，恒返回 `none`（fail-closed 为 `InvalidDelimiterStream`）。
   - **定理 3（`indentForTop_exact`，`unbounded`）**：`indentForTop` 恒 `≤ depth`，当且仅当当前 token 闭合栈顶匹配的分隔符时为 `depth - 1`，否则保持 `depth`。
2. **分隔符开闭双射与水平空白优先级层级（3 条有限域定理）**：
   - `is_opening`、`is_closing`、`delimiters_match`、`space_between_tokens`、`is_contextual_spacing`、`is_operator`（`crates/lang-frontend/src/formatting/kernel.rs`）：
   - **定理 4（`delimiterOpenClose_disjoint_and_bijection_spec`，`complete finite domain`）**：开/闭分隔符严格互斥，且 `delimitersMatchSym` 在三对分隔符（`()` / `[]` / `{}`）上构成精确双射。
   - **定理 5（`spaceBetweenTokens_suppression_priority_spec`，`complete finite domain`）**：任意硬抑制条件（字符串拼接、前/后抑制、后缀开括号、一元 `+`/`-`）或紧凑语境抑制条件均优先于 `pendingSpace` 与 `needsSpace`，恒返回 `false`。
   - **定理 6（`spaceBetweenTokens_fallback_and_contextual_spec`，`complete finite domain`）**：无抑制条件时退化为 `pendingSpace || needsSpace`；全部语境空白符号（`<`/`>`/`+`/`-`）均为运算符的子集。

### 1.2 Kani 有界验证（直接生产 Rust 共享内核）

在 `crates/lang-frontend/src/formatting/kernel_kani.rs` 中提供 3 个零堆分配 harness：

- `verify_delimiter_stack_balance_and_indent_len_6`（`#[kani::unwind(8)]`）：符号验证开/闭互斥与配对双射，并在长度 `≤ 6` 的任意分隔符序列上验证 `classify_delimiter_action`、`indent_for_top` 精确性与栈深度上界。
- `verify_spacing_suppression_and_unary_priority_exhaustive`：符号验证 `space_between_tokens` 在代表性 `TokenKind` 组合与全部布尔标志下严格遵守 5 级优先级规则。
- `verify_operator_contextual_and_comment_spacing_invariants`：符号验证 `is_contextual_spacing ⊆ is_operator`、`space_before_comment_after_token == !suppresses_space_after` 以及 `is_unary_plus_or_minus` 的精确充要条件。

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨 3 条定理为 `proved (model, unbounded)`、3 条定理为 `proved (model, complete finite domain)`；Kani 轨为 `validated (bounded Rust)`。
- 不引入任何外部 Cargo 依赖；Lean 4 工程 `formal/parser/f6_formatting/` 仅依赖 Lean 4 核心库（零 Mathlib）。
- 不修改现有格式化输出、错误类型或公开 Rust API。

## 3. 验收清单

- [x] `formal/parser/f6_formatting/F6Formatting.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6Formatting.lean`（6 条定理：3 `unbounded` + 3 `complete finite domain`，零 `sorry`、零警告）；`#print axioms` 实测：`delimiterStack_push_pop_balanced` 与 `delimiterStack_close_mismatch_or_empty_fails` 仅依赖 `[propext]`，`indentForTop_exact` 仅依赖 `[propext, Quot.sound]`，`delimiterOpenClose_disjoint_and_bijection_spec`、`spaceBetweenTokens_suppression_priority_spec` 与 `spaceBetweenTokens_fallback_and_contextual_spec` 零公理依赖
- [x] `verify_delimiter_stack_balance_and_indent_len_6`、`verify_spacing_suppression_and_unary_priority_exhaustive` 与 `verify_operator_contextual_and_comment_spacing_invariants` 本机 Kani 0.68.0 实跑通过（3/3 harnesses, 0 failures），`formatting::`（9/9，含生产 `format_source` 幂等与一元负号用例）单测、`cargo fmt --check`、`cargo clippy -p lang-frontend --all-targets -- -D warnings` 与 `scripts/check_rust_sizes.py --base e428bc5d` 通过
- [x] 接入 `parser-formal-f6.yml`（32 片 / 198 定理 / 89 harness），待 PR 远端主 CI 与 F6 双轨作业实跑验收后归档（已随既有 F6 PR 合入 `main` 并于 PR #511 批量归档）

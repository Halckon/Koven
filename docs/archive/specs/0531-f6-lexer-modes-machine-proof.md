# SPEC-0531：F6 第二十九片 `lexer` 模式栈、插值花括号深度、转义分类与字符字面量闭合双轨证明

> **性质**：交付合同 · **状态**：done · **读取时机**：实施或验收 F6 第二十九片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | done |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 1 / Lexer & Parser 形式化验证 F6 第二十九片 |
| 前置 Spec | [SPEC-0530](0530-f6-declaration-recovery-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0530](0530-f6-declaration-recovery-machine-proof.md) 确立的「Lean 4 模型证明 + Kani 有界生产 Rust 符号验证 + 路径触发轻量 CI」双轨路线，将 Phase 1 形式化验证向词法层延伸，对 `crates/lang-frontend/src/lexer/scanner.rs` 中的 `Mode` 模式栈（`Normal` / `String` / `Interpolation`）、插值花括号嵌套深度、字符串/字符转义分类与字符字面量闭合规则提取零分配共享纯内核至 `crates/lang-frontend/src/lexer/kernel.rs`，补齐双轨机器证明（累计至 29 片 / 180 条 Lean 4 定理 / 80 个 Kani harness）。不改变任何现有词法行为、span 或诊断。

### 1.1 证明对象与源码对应

1. **Lexer 模式栈严格交替、插值花括号深度与字符字面量闭合（4 条无界定理）**：
   - `interpolation_close_brace_action`、`is_valid_char_literal_finish` 与 `char_literal_sets_terminal_eof`（`crates/lang-frontend/src/lexer/kernel.rs`）：由 `scanner.rs` 直接共享。
   - **定理 1（`lexerModeStack_preserves_bottom_and_alternation`，`unbounded`）**：从 `[Normal]` 出发，任意长度的模式事件序列 `evs : List ModeEvent` 始终保持栈底为 `Normal`（永不弹空），且栈底之上 `String` 与 `Interpolation` 严格交替。
   - **定理 2（`interpolationCloseBrace_exact`，`unbounded`）**：`depth = 0` 时 `}` 关闭当前插值模式；`depth > 0` 时 `}` 将嵌套深度减 1 并输出普通 `RightBrace`。
   - **定理 3（`charLiteralFinish_spec`，`unbounded`）**：字符字面量仅在 `closed = true ∧ valid = true ∧ scalarCount = 1` 时合法；`terminal_error_at_eof` 仅在 `!closed ∧ atEof` 时置位。
   - **定理 4（`interpolationBraceBalance_spec`，`unbounded`）**：插值关闭后后续花括号操作保持已关闭；任意匹配的一对 `{` / `}` 保持外围 `brace_depth` 不变。
2. **EOF 模式诊断防重报与转义超集分类（2 条有限域定理）**：
   - `eof_mode_diagnostic`、`is_common_escape`、`is_string_escape` 与 `classify_string_escape`（`crates/lang-frontend/src/lexer/kernel.rs`）：
   - **定理 5（`eofModeDiagnostic_spec`，`complete finite domain`）**：当 `terminalErrorAtEof = true` 或模式为 `Normal` 时恒不重复发射 EOF 诊断；否则精确区分 `String → UnterminatedString` 与 `Interpolation → UnterminatedInterpolation`。
   - **定理 6（`stringEscape_and_commonEscape_spec`，`complete finite domain`）**：`isStringEscape` 恰好比 `isCommonEscape` 多允许 `$`，且 `classifyStringEscape` 将 `Option EscapeCharClass` 划分为四类互不相交的动作（`TerminalAtEof` / `TerminateOnNewline` / `ValidEscape` / `InvalidInPlace`）。

### 1.2 Kani 有界验证（直接生产 Rust 共享内核）

在 `crates/lang-frontend/src/lexer/kernel_kani.rs` 中提供 3 个零堆分配 harness：

- `verify_lexer_mode_stack_alternation_and_eof_len_6`（`#[kani::unwind(8)]`）：在长度 `≤ 6` 的任意符号模式事件序列下验证 `[Normal]` 栈底保留、`String`/`Interpolation` 严格交替、`interpolation_close_brace_action` 与 `eof_mode_diagnostic` 一致性。
- `verify_escape_classification_and_superset_exhaustive`：对任意 Unicode `char` 与 `Option<char>` 验证 `is_common_escape`、`is_string_escape`（含超集差集恰好为 `'$'`）及 `classify_string_escape`。
- `verify_char_literal_finish_and_eof_diagnostic_exhaustive`：符号验证 `is_valid_char_literal_finish`、`char_literal_sets_terminal_eof` 与 `interpolation_close_brace_action`。

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨 4 条定理为 `proved (model, unbounded)`、2 条定理为 `proved (model, complete finite domain)`；Kani 轨为 `validated (bounded Rust)`。
- 不引入任何外部 Cargo 依赖；Lean 4 工程 `formal/parser/f6_lexer_modes/` 仅依赖 Lean 4 核心库（零 Mathlib）。
- 不修改现有词法分析行为、诊断文本或公开 Rust API。

## 3. 验收清单

- [x] `formal/parser/f6_lexer_modes/F6LexerModes.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6LexerModes.lean`（6 条定理：4 `unbounded` + 2 `complete finite domain`，零 `sorry`、零警告）；`#print axioms` 实测：`lexerModeStack_preserves_bottom_and_alternation` 仅依赖 `[propext]`，`interpolationCloseBrace_exact`、`charLiteralFinish_spec` 与 `interpolationBraceBalance_spec` 仅依赖 `[propext, Quot.sound]`，`eofModeDiagnostic_spec` 与 `stringEscape_and_commonEscape_spec` 零公理依赖
- [x] `verify_lexer_mode_stack_alternation_and_eof_len_6`、`verify_escape_classification_and_superset_exhaustive` 与 `verify_char_literal_finish_and_eof_diagnostic_exhaustive` 本机 Kani 0.68.0 实跑通过（3/3 harnesses, 0 failures），`lexer::kernel_tests`（2/2，含嵌套插值花括号与 EOF 非法转义生产 `lex` 用例）单测、`cargo fmt --check`、`cargo clippy -p lang-frontend --all-targets -- -D warnings` 与 `scripts/check_rust_sizes.py --base e428bc5d` 通过
- [x] 接入 `parser-formal-f6.yml`（29 片 / 180 定理 / 80 harness），待 PR 远端主 CI 与 F6 双轨作业实跑验收后归档（已随既有 F6 PR 合入 `main` 并于 PR #511 批量归档）

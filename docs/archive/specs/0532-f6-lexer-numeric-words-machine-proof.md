# SPEC-0532：F6 第三十片 `lexer/numeric_and_words` 数字下划线状态机、数值后缀、标识符字节与最长匹配符号/词表双轨证明

> **性质**：交付合同 · **状态**：done · **读取时机**：实施或验收 F6 第三十片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | done |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 1 / Lexer & Parser 形式化验证 F6 第三十片 |
| 前置 Spec | [SPEC-0531](0531-f6-lexer-modes-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0531](0531-f6-lexer-modes-machine-proof.md) 确立的词法层双轨证明路线，对 `crates/lang-frontend/src/lexer/scanner.rs` 中的数字/下划线分隔扫描状态机（十进制/十六进制/二进制/小数部分共享）、数值字面量后缀分类（`L` / `u` / `U` / `uL` / `UL` / `f` / `F`）、标识符 ASCII 字节层级、`!in`/`!is` 复合词边界守卫、40 项 `FIXED_SYMBOLS` 最长匹配前缀顺序及 36 个关键字与 11 个保留字互不相交性提取零分配共享纯内核至 `crates/lang-frontend/src/lexer/numeric_and_words.rs`，补齐双轨机器证明（累计至 30 片 / 186 条 Lean 4 定理 / 83 个 Kani harness）。不改变任何现有词法行为、span 或诊断。

### 1.1 证明对象与源码对应

1. **数字/下划线状态机（3 条无界定理）**：
   - `DigitScanState`（`step_digit` / `step_underscore` / `finish_valid`，`crates/lang-frontend/src/lexer/numeric_and_words.rs`）：由 `scanner.rs` 十六进制、二进制、十进制整数与小数部分扫描直接共享。
   - **定理 1（`digitScanState_accepts_iff_wellFormed`，`unbounded`）**：对任意有限长序列 `xs : List DigitChar`，`DigitScanState` 接受当且仅当序列非空、首尾均为数字且不存在相邻 `__`。
   - **定理 2（`digitScanState_invalidUnderscore_monotone`，`unbounded`）**：一旦 `invalidUnderscore = true`，后续任意数字或下划线均无法清除该标记，且 `finishValid` 恒为 `false`。
   - **定理 3（`digitScanState_digitsOnly_nonempty_valid`，`unbounded`）**：任意非空纯数字序列 `List.replicate (n + 1) .digit` 恒通过 `finishValid`。
2. **数值后缀、标识符字节层级、复合词边界与符号/词表不变式（3 条有限域定理）**：
   - `classify_radix_integer_suffix`、`classify_decimal_numeric_kind`、`is_identifier_start`、`is_identifier_continue`、`compound_word_boundary_allows`、`FIXED_SYMBOLS`、`fixed_symbol`、`keyword` 与 `reserved_word`（`crates/lang-frontend/src/lexer/numeric_and_words.rs`）：
   - **定理 4（`classifyNumericSuffix_spec`，`complete finite domain`）**：两类后缀分类器消耗字节数恒 `≤ 2`；带小数点字面量恒归类为 `.float` 且永不吞并 `L`/`u`；无小数点且首字节非 `f`/`F` 时与进制整数后缀分类完全一致。
   - **定理 5（`identifierByte_subset_and_compoundWordBoundary_spec`，`complete finite domain`）**：`isIdentStart` 为 `isIdentContinue` 的严格子集且精确差集为 ASCII 数字；`compoundWordBoundaryAllows` 拒绝当且仅当后继字节为标识符续字符。
   - **定理 6（`fixedSymbol_longestMatch_and_wordDisjoint_spec`，`complete finite domain`）**：关键字与保留字类别互不相交；任意前缀敏感符号族中，较长拼写严格排在较短前缀之前（`symbolTableOrder long < symbolTableOrder short`）。

### 1.2 Kani 有界验证（直接生产 Rust 共享内核）

在 `crates/lang-frontend/src/lexer/numeric_and_words_kani.rs` 中提供 3 个零堆分配 harness：

- `verify_digit_scan_state_equivalence_len_6`（`#[kani::unwind(8)]`）：在长度 `≤ 6` 的任意符号数字/下划线序列下验证 `DigitScanState::finish_valid` 与独立规范（非空、首尾数字、无相邻 `__`）完全等价。
- `verify_numeric_suffix_and_identifier_bytes_exhaustive`：全量符号验证 `is_identifier_start`、`is_identifier_continue`、`compound_word_boundary_allows`、`classify_radix_integer_suffix` 与 `classify_decimal_numeric_kind`。
- `verify_digit_scan_state_monotonicity_and_digits_only_len_6`（`#[kani::unwind(8)]`）：符号验证 `DigitScanState.invalid_underscore` 在任意 `≤ 6` 步输入下的单调不可逆性，以及 `1..=6` 位纯数字序列恒通过 `finish_valid`（全量 40 项 `FIXED_SYMBOLS` 最长匹配、复合词边界与 36/11 词表穷举互斥由 `lexer::numeric_and_words_tests` 覆盖）。

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨 3 条定理为 `proved (model, unbounded)`、3 条定理为 `proved (model, complete finite domain)`；Kani 轨为 `validated (bounded Rust)`。
- 不引入任何外部 Cargo 依赖；Lean 4 工程 `formal/parser/f6_lexer_numeric_words/` 仅依赖 Lean 4 核心库（零 Mathlib）。
- 不修改现有词法分析行为、诊断文本或公开 Rust API。

## 3. 验收清单

- [x] `formal/parser/f6_lexer_numeric_words/F6LexerNumericWords.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6LexerNumericWords.lean`（6 条定理：3 `unbounded` + 3 `complete finite domain`，零 `sorry`、零警告）；`#print axioms` 实测：`digitScanState_accepts_iff_wellFormed`、`digitScanState_invalidUnderscore_monotone` 与 `digitScanState_digitsOnly_nonempty_valid` 仅依赖 `[propext]`，`classifyNumericSuffix_spec`、`identifierByte_subset_and_compoundWordBoundary_spec` 与 `fixedSymbol_longestMatch_and_wordDisjoint_spec` 零公理依赖
- [x] `verify_digit_scan_state_equivalence_len_6`、`verify_numeric_suffix_and_identifier_bytes_exhaustive` 与 `verify_digit_scan_state_monotonicity_and_digits_only_len_6` 本机 Kani 0.68.0 实跑通过（3/3 harnesses, 0 failures），`lexer::numeric_and_words_tests`（3/3，含下划线数字/后缀/最长匹配符号与 `!in`/`!is` 边界生产 `lex` 用例）单测、`cargo fmt --check`、`cargo clippy -p lang-frontend --all-targets -- -D warnings` 与 `scripts/check_rust_sizes.py --base e428bc5d` 通过
- [x] 接入 `parser-formal-f6.yml`（30 片 / 186 定理 / 83 harness），待 PR 远端主 CI 与 F6 双轨作业实跑验收后归档（已随既有 F6 PR 合入 `main` 并于 PR #511 批量归档）

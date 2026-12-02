# SPEC-0538：F6 第三十六片 `type_checking/literal_value` 整数字面量幅值解码双轨证明

> **性质**：交付合同 · **状态**：done · **读取时机**：实施或验收 F6 第三十六片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | done |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 2 / Type Checking 形式化验证 F6 第三十六片 |
| 前置 Spec | [SPEC-0537](0537-f6-argument-mapping-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0537](0537-f6-argument-mapping-machine-proof.md) 推进 Phase 2 类型检查与常量求值共享字面量解码，将 `crates/lang-frontend/src/type_checking/literal_value.rs` 中的整数字面量幅值解码抽离至零分配纯字节共享内核 `crates/lang-frontend/src/type_checking/literal_value_kernel.rs`（`strip_integer_suffix`、`split_integer_radix`、`ascii_digit_value`、`integer_literal_magnitude_bytes`），由生产入口 `integer_literal_magnitude` 直接调用，补齐双轨机器证明（累计至 36 片 / 222 条 Lean 4 定理 / 101 个 Kani harness）。不改变任何字面量解码语义或公开 Rust API。

### 1.1 证明对象与源码对应

全部 6 条 Lean 4 定理均为无界（`unbounded`）模型证明：

1. **`asciiDigitValue_lt_radix`（`unbounded`）**：`asciiDigitValue` 对任意字节与基数仅接受严格小于 `radix` 的数字值。
2. **`decodeDigits_rejects_malformed_underscores`（`unbounded`）**：空序列、前导下划线、连续下划线与尾随下划线恒被 `decodeDigits` 拒绝。
3. **`decodeDigitsAux_append_digit`（`unbounded`）**：在任意已接受数字序列后追加合法数字 `b`（值 `d`）恒使解码结果精确变为 `val * radix + d`。
4. **`decodeDigitsAux_single_underscore`（`unbounded`）**：在任意两段合法数字序列之间插入单个下划线不改变解码幅值。
5. **`splitRadix_radix_and_length`（`unbounded`）**：`splitRadix` 恒返回 `{2, 10, 16}` 中的合法基数；`0x`/`0X`/`0b`/`0B` 前缀精确剥离 2 字节，十进制分支保持原长不变。
6. **`stripSuffixRev_length_delta`（`unbounded`）**：`stripSuffixRev` 按 `IntegerLiteralKind` 精确剥离 0/1/2 字节后缀（`Unsuffixed` 0、`Long`/`Unsigned` 1、`UnsignedLong` 2）。

### 1.2 Kani 有界验证（直接生产 Rust 共享内核）

在 `crates/lang-frontend/src/type_checking/literal_value_kernel_kani.rs` 中提供 3 个零堆分配 harness：

- `verify_ascii_digit_value_and_radix_bounds`：对任意 `u8` 字节与 `{2, 10, 16}` 基数验证 `ascii_digit_value` 与独立规范等价且输出 `< radix`。
- `verify_strip_suffix_and_split_radix_len_6`（`#[kani::unwind(8)]`）：对长度 `0..=6` 的任意字节切片与 4 种 `IntegerLiteralKind` 验证 `strip_integer_suffix` 与 `split_integer_radix` 的精确前缀/后缀剥离行为。
- `verify_integer_literal_magnitude_underscores_and_decimal_roundtrip`（`#[kani::unwind(7)]`）：对任意 `0..=9999` 验证纯十进制与单下划线分隔形式经生产 `integer_literal_magnitude_bytes` 精确往返，且前导/尾随/连续下划线恒被拒绝。

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨 6 条定理均为 `proved (model, unbounded)`；Kani 轨为 `validated (bounded Rust)`。
- 不引入任何外部 Cargo 依赖；Lean 4 工程 `formal/parser/f6_literal_value/` 仅依赖 Lean 4 核心库（零 Mathlib）。
- 不修改现有字面量解码行为、溢出语义或公开 Rust API。

## 3. 验收清单

- [x] `formal/parser/f6_literal_value/F6LiteralValue.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6LiteralValue.lean`（6 条 `unbounded` 定理，零 `sorry`、零警告）；`#print axioms` 实测：`splitRadix_radix_and_length` 仅依赖 `[propext, Classical.choice, Quot.sound]`，其余 5 条定理仅依赖 `[propext]`
- [x] `verify_ascii_digit_value_and_radix_bounds`、`verify_strip_suffix_and_split_radix_len_6` 与 `verify_integer_literal_magnitude_underscores_and_decimal_roundtrip` 本机 Kani 0.68.0 实跑通过（3/3 harnesses, 0 failures），`type_checking::literal_value` 单测、`cargo fmt --check`、`cargo clippy -p lang-frontend --all-targets -- -D warnings` 与 `scripts/check_rust_sizes.py --base e428bc5d` 通过
- [x] 接入 `parser-formal-f6.yml`（36 片 / 222 定理 / 101 harness），待 PR 远端主 CI 与 F6 双轨作业实跑验收后归档（已随既有 F6 PR 合入 `main` 并于 PR #511 批量归档）

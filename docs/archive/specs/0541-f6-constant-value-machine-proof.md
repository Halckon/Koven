# SPEC-0541：F6 第三十九片 `type_checking/constant_value` 常量整数运算与字符串长度不变量双轨证明

> **性质**：交付合同 · **状态**：done · **读取时机**：实施或验收 F6 第三十九片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | done |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 2 / Type Checking 形式化验证 F6 第三十九片 |
| 前置 Spec | [SPEC-0540](0540-f6-integer-range-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

将 `crates/lang-frontend/src/type_checking/constant_value.rs` 与 `string_length.rs` 中的纯数学与类型域判定（`integer_bounds`、`integer_in_bounds`、`integer_bitwise`、`eval_integer_div_rem`、`checked_string_length`、`accepts_prefix_operand`、`accepts_binary_operand`、`accepts_constant_type`）抽离至零分配共享纯内核 `crates/lang-frontend/src/type_checking/constant_value_kernel.rs`，由生产代码与 Kani harness 直接共享，补齐双轨机器证明（累计至 39 片 / 240 条 Lean 4 定理 / 110 个 Kani harness）。不改变任何常量求值语义或公开 Rust API。

### 1.1 证明对象与源码对应

6 条 Lean 4 定理覆盖 3 条无界（`unbounded`）与 3 条完整有限域（`complete finite domain`）：

1. **`checkedStringLength_exact_and_bounded`（`unbounded`）**：`checkedStringLength` 满足交换律，且返回 `some s` 当且仅当 `left + right = s ∧ s ≤ MAX_STRING_BYTE_LENGTH`。
2. **`integerBounds_width_and_signedness`（`complete finite domain`）**：8 种整数内建类型均包含 `0`、跨度精确为 `2^w - 1`，且有符号当且仅当 `min < 0`、无符号当且仅当 `min = 0`。
3. **`evalIntegerDivRem_rejects_zero_and_min_neg1`（`unbounded`）**：对全部整数类型与任意操作数，除法与取余拒绝且仅拒绝除数为 `0` 或 `(MIN, -1)`。
4. **`restoreSigned_in_bounds_and_shiftMask_lt_width`（`unbounded`）**：位宽掩码后的任意 `bits ∈ [0, max - min]` 经符号恢复恒落回 `[min, max]`，且移位计数取模后严格 `< width`。
5. **`acceptsPrefix_and_constantType_exact`（`complete finite domain`）**：精确刻画 3 种前缀运算符 × 18 种内建类型的合法域以及常量类型域（8 种整数 + `Boolean`/`Char`/`String`）。
6. **`acceptsBinary_exact_domain_partition`（`complete finite domain`）**：精确划分 25 种二元运算符 × 18 种内建类型的常量运算合法域。

### 1.2 Kani 有界验证（生产共享内核）

在 `crates/lang-frontend/src/type_checking/constant_value_kernel_kani.rs` 中提供 3 个零堆分配 harness：

- `verify_integer_bounds_and_constant_domain_exhaustive`：穷举全部 18 种 `BuiltinType` × 3 种 `PrefixOperator` × 25 种 `BinaryOperator`，对照独立参考表验证 `integer_bounds`、`integer_in_bounds`、`accepts_constant_type`、`accepts_prefix_operand` 与 `accepts_binary_operand`。
- `verify_integer_bitwise_and_div_rem_in_bounds`：在全部 8 种整数类型上验证 `integer_bitwise` 截断与符号恢复恒落回 `[min, max]`，验证 `eval_integer_div_rem` 对 `0` 与 `(MIN, -1)` 的拒绝及 8 位有符号整数全穷举。
- `verify_checked_string_length_exact_and_commutative`：在任意 `u64 × u64` 上验证 `checked_string_length` 的交换律、防溢出与 `MAX_STRING_BYTE_LENGTH` 上界精确性。

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨 3 条定理为 `proved (model, unbounded)`、3 条定理为 `proved (model, complete finite domain)`；Kani 轨为 `validated (bounded Rust)`。
- 不引入任何外部 Cargo 依赖；Lean 4 工程 `formal/parser/f6_constant_value/` 仅依赖 Lean 4 核心库（零 Mathlib）。
- 不修改现有 `ConstValue` 或 `string_length` 的公开 API 或行为。

## 3. 验收清单

- [x] `formal/parser/f6_constant_value/F6ConstantValue.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6ConstantValue.lean`（6 条定理：3 `unbounded` + 3 `complete finite domain`，零 `sorry`、零警告）；`#print axioms` 实测：`checkedStringLength_exact_and_bounded`、`integerBounds_width_and_signedness` 与 `evalIntegerDivRem_rejects_zero_and_min_neg1` 仅依赖 `[propext]`，`restoreSigned_in_bounds_and_shiftMask_lt_width` 仅依赖 `[propext, Quot.sound]`，`acceptsPrefix_and_constantType_exact` 与 `acceptsBinary_exact_domain_partition` 零公理依赖
- [x] `verify_integer_bounds_and_constant_domain_exhaustive`、`verify_integer_bitwise_and_div_rem_in_bounds` 与 `verify_checked_string_length_exact_and_commutative` 本机 Kani 0.68.0 实跑通过（3/3 harnesses, 0 failures），`type_checking::constant_value` 与 `type_checking::string_length` 单测、`cargo fmt --check`、`cargo clippy -p lang-frontend --all-targets -- -D warnings` 与 `scripts/check_rust_sizes.py --base e428bc5d` 通过
- [x] 接入 `parser-formal-f6.yml`（39 片 / 240 定理 / 110 harness），待 PR 远端主 CI 与 F6 双轨作业实跑验收后归档（已随既有 F6 PR 合入 `main` 并于 PR #511 批量归档）

# SPEC-0540：F6 第三十八片 `type_checking/integer_range` 整数内建与范围运算派发双轨证明

> **性质**：交付合同 · **状态**：done · **读取时机**：实施或验收 F6 第三十八片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | done |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 2 / Type Checking 形式化验证 F6 第三十八片 |
| 前置 Spec | [SPEC-0539](0539-f6-capture-rules-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

补齐 `crates/lang-frontend/src/type_checking/integer.rs` 与 `crates/lang-frontend/src/type_checking/integer_range.rs` 中全部纯判定函数（`is_integer_builtin`、`range_endpoint`、`select_range_operation`、`IntegerRangeOperationKind::operator`）的双轨机器证明（累计至 38 片 / 234 条 Lean 4 定理 / 107 个 Kani harness）。不改变任何类型检查语义或公开 Rust API。

### 1.1 证明对象与源码对应

全部 6 条 Lean 4 定理均为完整有限域（`complete finite domain`）穷举证明（覆盖全部 18 种 `BuiltinType` × 25 种 `BinaryOperator` × 6 种 `IntegerRangeOperationKind`）：

1. **`isIntegerBuiltin_and_rangeEndpoint_sound`（`complete finite domain`）**：`rangeEndpoint` 仅映射 `IntRange → Int` 与 `LongRange → Long`，其端点恒为整数内建类型，且范围类型本身恒不为整数内建类型。
2. **`rangeOpOperator_injective`（`complete finite domain`）**：`IntegerRangeOperationKind::operator` 在 6 种范围操作上是严格单射。
3. **`selectRangeOp_construction_exact`（`complete finite domain`）**：`..` 与 `..<` 恒进入范围派发（永不返回 `none`），且成功当且仅当左右操作数同为 `(Int, Int)` 或 `(Long, Long)`。
4. **`selectRangeOp_membership_exact`（`complete finite domain`）**：`in` / `!in` 当且仅当右操作数为范围类型时进入范围派发，且成功返回 `Boolean` 当且仅当左操作数精确等于其端点类型。
5. **`selectRangeOp_equality_exact`（`complete finite domain`）**：`==` / `!=` 当且仅当任一操作数为范围类型时进入范围派发，且成功返回 `Boolean` 当且仅当两侧同型。
6. **`selectRangeOp_operator_roundtrip`（`complete finite domain`）**：对全部 `25 × 19 × 19` 组合，凡被 `selectRangeOp` 接受的范围操作 `k`，`rangeOpOperator k` 恒精确回溯至输入二元运算符。

### 1.2 Kani 有界验证（直接生产 Rust 共享内核）

在 `crates/lang-frontend/src/type_checking/integer_range_kani.rs` 中提供 3 个零堆分配 harness：

- `verify_integer_builtin_and_range_endpoint_partition`：穷举全部 18 种 `BuiltinType`，验证 `is_integer_builtin` 8 整数划分及 `range_endpoint` 端点不变量。
- `verify_select_range_operation_operator_roundtrip_and_construction`：在全部 `25 × 19 × 19` 组合上验证生产 `select_range_operation` 与 `IntegerRangeOperationKind::operator` 往返及 `..`/`..<` 构造规则。
- `verify_select_range_operation_membership_and_equality_exact`：在全部 `25 × 19 × 19` 组合上验证 `in`/`!in`、`==`/`!=` 及全部 19 种无关二元运算符的精确行为。

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨 6 条定理均为 `proved (model, complete finite domain)`；Kani 轨为 `validated (bounded Rust)`。
- 不引入任何外部 Cargo 依赖；Lean 4 工程 `formal/parser/f6_integer_range/` 仅依赖 Lean 4 核心库（零 Mathlib）。
- 不修改现有 `integer.rs`、`integer_range.rs` 的公开 API 或行为。

## 3. 验收清单

- [x] `formal/parser/f6_integer_range/F6IntegerRange.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6IntegerRange.lean`（6 条 `complete finite domain` 定理，零 `sorry`、零警告）；`#print axioms` 实测：`isIntegerBuiltin_and_rangeEndpoint_sound` 仅依赖 `[propext, Quot.sound]`，`selectRangeOp_operator_roundtrip` 仅依赖 `[propext]`，其余 4 条定理零公理依赖
- [x] `verify_integer_builtin_and_range_endpoint_partition`、`verify_select_range_operation_operator_roundtrip_and_construction` 与 `verify_select_range_operation_membership_and_equality_exact` 本机 Kani 0.68.0 实跑通过（3/3 harnesses, 0 failures），`type_checking::integer_range` 单测（2/2）、`cargo fmt --check`、`cargo clippy -p lang-frontend --all-targets -- -D warnings` 与 `scripts/check_rust_sizes.py --base e428bc5d` 通过
- [x] 接入 `parser-formal-f6.yml`（38 片 / 234 定理 / 107 harness），待 PR 远端主 CI 与 F6 双轨作业实跑验收后归档（已随既有 F6 PR 合入 `main` 并于 PR #511 批量归档）

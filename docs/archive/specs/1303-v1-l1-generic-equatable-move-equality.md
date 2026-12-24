# SPEC-1303：泛型 `T: Equatable` 函数体支持 MoveOnly `value class` / `enum class` 的 `==`/`!=`

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `subset/expression.rs` 与 `build/value.rs` 对借用 MoveOnly `Equatable` 参数相等性降低时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-batch20@45389052d` |
| 所属 Phase | 2、3、4 |
| 路线图 | [L1](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 根因：在 `fun <T: Equatable> eq(a: T, b: T): Boolean = a == b` 以 MoveOnly 类型（如 `Tag`、`Msg`）实例化时，`a`、`b` 为 `ParameterMode::Borrow` 的 MoveOnly 参数；`subset/expression.rs` 的 `binary()` 无条件调用 `self.expression(left) && self.expression(right)`，被 `name()` 按值读取规则拒绝并回落到 `UnsupportedNode`，而 `build/value.rs` 的 `nominal_equality` 在 `plan.uses_loans()` 时原本就通过 `equality_operand_loan` 直接共享借用 `Name`/`This`。
2. 实现：在 `crates/lang-codegen/src/ssa/refine/subset/expression.rs` 的 `binary()` 中，当 `plan.uses_loans()` 为真且操作数（去括号后）为 `Expression::Name | Expression::This` 且指向 `known` 非 callable 符号时直接准入。
3. 边界说明：含 `String?` 字段的 MoveOnly 值类（如 `User(String, String?)`）目前在前端 `hashability.rs` 中尚未满足 `Equatable` 上界（报 `L0161`），不在本片范围。
4. 回归测试（`crates/lang-cli/tests/native_cli/equality_capability.rs`）：新增 `generic_equatable_move_only_value_and_enum_work_on_both_entries`，覆盖双入口 `eq`/`neq` 泛型调用 MoveOnly `Tag` 与 `Msg`。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli equality_capability` | **23/23 通过**（10.48s，含新增 `generic_equatable_move_only_value_and_enum_work_on_both_entries`）。 |
| 文件行数门禁 | `wc -l`（改动 `.rs` 文件） | `subset/expression.rs` 991、`equality_capability.rs` 671（均 ≤ 1000）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

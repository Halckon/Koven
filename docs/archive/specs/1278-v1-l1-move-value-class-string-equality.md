# SPEC-1278：含 `String` 字段的 MoveOnly `value class` 支持直接 `==`/`!=`

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `value_equality.rs` 与 `build/value.rs` 对含 `String` 字段的 MoveOnly `value class` 直接相等性的借用/drop 降低时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@5b983eb29`（`feature/v1-n08-batch16`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [L1](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 根因：`ValueEquality::nominal` 仅覆盖 Copyable 名义类型，含 `String` 字段的 MoveOnly `value class`（及嵌套 MoveOnly 值类）直接 `==`/`!=` 被拒绝。若简单复用按值 `ROp::Copy` 会违反 MoveOnly 约束，若按 `self.required()` 取值再借用会导致局部绑定被移动且与 `UnitDropFact` 冲突。
2. 实现：
   - `crates/lang-codegen/src/ssa/refine/value_equality.rs`：新增 `ValueEquality::String`、`ValueEquality::move_value_class`、`for_move_field` 与 `uses_loans`。
   - `crates/lang-codegen/src/ssa/refine/subset/expression.rs` 与 `subset.rs`：在 `binary()` 与 `compares_discriminants` 中准入 `ValueEquality::move_value_class`。
   - `crates/lang-codegen/src/ssa/refine/build/expression.rs`：将 `ValueEquality::move_value_class` 分派到 `nominal_equality`。
   - `crates/lang-codegen/src/ssa/refine/build/value.rs`：
     - 新增 `equality_operand_loan()`：对 `Expression::Name`/`Expression::This` 直接走 `owner_loan(..., LoanKind::Shared, span)` 共享借用，不消费原绑定；对临时构造通过 `required()` + `lend()` 借用。
     - 新增 `branch_move_value_equality()`：通过 `SharedFieldLoan` + `StringEqual` / `ReadLoan` + `branch_value_equality` 递归比较字段，并在 `fail`/`next` 块对称结束字段借用。
     - 在 `equal`/`unequal` 分支结束操作数借用并汇入 `join` 后，消费 `AfterExpression(left)`、`AfterExpression(right)`、`AfterBinaryOperands(expression)`；对无前端 `UnitDropFact` 的临时 MoveOnly 构造显式 `deliver` 并 `ROp::Drop`。
3. 回归测试（`crates/lang-cli/tests/native_cli/equality_capability.rs`）：新增 `move_only_value_class_with_string_fields_equality_on_both_entries`（覆盖局部绑定、临时构造与嵌套 `Outer(Tag, String)` 双入口）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli equality_capability` | **18/18 通过**（9.10s），含新增 `move_only_value_class_with_string_fields_equality_on_both_entries`。 |
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli value_class_equality` | **30/30 通过**（20.31s）。 |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（0.98s）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

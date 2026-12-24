# SPEC-1301：MoveOnly `value class` 的可空与嵌套可空 `value class?` 字段支持直接 `==`/`!=`

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `verify.rs`、`llvm/adapter/map.rs` 与 `value_equality.rs` 对非 niche `InlineNullable<Aggregate>` 借用分支与相等性降低时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-batch20@147a9e8e3` |
| 所属 Phase | 2、3、4 |
| 路线图 | [L1](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 根因：对含 `Tag?`（非 niche `InlineNullable<Aggregate>`）字段的 MoveOnly `value class` 进行借用相等性比较时，`verify.rs` 的 `NullableLoanBranch` 未准入 `Shared` 借用的 `InlineNullable<Aggregate | TaggedUnion>`，`llvm/adapter/map.rs` 的 `nullable_loan_view_pointer` 亦未对 `inline_nullable(ty) == Some((_, false))` 执行 `struct_gep(_, 1)`；`value_equality.rs` 的 `for_move_field` 仅放行了 `String?`。
2. 实现：
   - `crates/lang-codegen/src/ssa/verify.rs`：在 `NullableLoanBranch` 内层类型校验中允许 `LoanKind::Shared` + `module.inline_nullable(target)` 且内层为 `Aggregate | TaggedUnion`。
   - `crates/lang-codegen/src/llvm/adapter/map.rs`：`nullable_loan_view_pointer` 对 `matches!(self.module.inline_nullable(ty), Some((_, false)))` 与 `map_result_value` 一样取结构体字段 1。
   - `crates/lang-codegen/src/ssa/refine/value_equality.rs`：`for_move_field` 将 `UnitTypeKind::Nullable(inner)` 放宽为 `String` 或 `copyability(inner) != Copyable`。
3. 边界说明：含可空 MoveOnly `enum class?` 字段的构造（如 `value class Envelope(val msg: Msg?)` 的 `Envelope(Msg.Text("hi"))`）在构造期本身仍返回 `UnsupportedNode`，不在本片范围。
4. 回归测试（`crates/lang-cli/tests/native_cli/equality_capability.rs`）：新增 `move_only_nullable_value_class_fields_equality_on_both_entries`，覆盖双入口 `Holder(Tag?)` 与嵌套 `Outer(Holder?)`（含局部与临时 `Outer(null)`）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli equality_capability` | **21/21 通过**（10.25s，含新增 `move_only_nullable_value_class_fields_equality_on_both_entries`）。 |
| 文件行数门禁 | `wc -l`（改动 `.rs` 文件） | `verify.rs` 947、`equality_capability.rs` 616、`llvm/adapter/map.rs` 523、`value_equality.rs` 434（均 ≤ 1000）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

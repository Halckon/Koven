# SPEC-1288：顶层可空 MoveOnly `value class?` 直接 `==`/`!=` 支持

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `value_equality.rs` 的 `move_value_class` 对顶层 `Tag?` / `Holder?` 相等性解包时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-batch20@b5734142d` |
| 所属 Phase | 2、3、4 |
| 路线图 | [L1](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 根因：`ValueEquality::move_value_class` 未解包顶层 `UnitTypeKind::Nullable(inner)`，导致 `val a: Tag? = Tag("x"); val b: Tag? = null; a == b` 直接返回 `UnsupportedNode`（尽管 `SPEC-1286/1287` 已支持 `NullableLoanBranch` 与 `branch_move_nullable_equality`）。
2. 实现：在 `crates/lang-codegen/src/ssa/refine/value_equality.rs` 的 `move_value_class` 中解包 `UnitTypeKind::Nullable(inner)`，对 `inner` 生成计划后以 `ValueEquality::Nullable(inner, Box::new(inner_plan))` 包装返回。
3. 边界说明：顶层 `val m: Msg? = Msg.Text("hi")` 仍受限于可空 MoveOnly `enum class` 构造/包装本身返回 `UnsupportedNode`，不在本片范围。
4. 回归测试（`crates/lang-cli/tests/native_cli/equality_capability.rs`）：新增 `top_level_nullable_move_only_value_class_equality_on_both_entries`，覆盖双入口 `Tag?` 与嵌套可空 `Holder?`（含 `==`、`!=` 与 `null` 比较）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli equality_capability` | **22/22 通过**（10.18s，含新增 `top_level_nullable_move_only_value_class_equality_on_both_entries`）。 |
| 文件行数门禁 | `wc -l`（改动 `.rs` 文件） | `value_equality.rs` 444、`equality_capability.rs` 642（均 ≤ 1000）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

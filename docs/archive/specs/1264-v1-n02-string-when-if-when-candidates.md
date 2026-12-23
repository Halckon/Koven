# SPEC-1264：String `when` 的 `if`/`when` 表达式候选准入

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 String `when` 分支控制流表达式候选准入与临时值清理时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-batch17@ee44fc8e6` |
| 代码提交 | `a59f5be1a` |
| 所属 Phase | 2、3、4 |
| 路线图 | [N02](../../roadmap/by-stage.md) |
| 规范 | [Guide 06](../../guide/06-blocks-control-flow.md) |

## 范围

1. 在 `crates/lang-frontend/src/ownership_checking/compilation_unit/dataflow/drop_planner/string_when.rs` 的 `string_when_candidates` 中放宽候选门控，将 `Expression::If { .. } | Expression::When { .. }` 并入与 `Expression::String | Expression::Call | Expression::Binary(Add)` 相同的临时值检查（`is_string_expression && is_move_only_temporary && expression_falls_through != Some(false)`）。
2. 在 `crates/lang-codegen/src/ssa/refine/subset/named_route/when.rs` 的 `string_when_candidate` 中同步将 `Expression::If { .. } | Expression::When { .. }` 并入 `BuiltinType::String && self.expression(expression)` 准入门控。
3. 在 `crates/lang-cli/tests/native_cli/nullable_when_copyable.rs` 新增 `string_when_supports_if_and_when_expr_candidates_on_both_entries`，覆盖非空 `String` 主语下的 `if`/`when` 表达式候选与可空 `String?` 主语下的 `if` 表达式候选（单文件与项目双入口）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `cargo test -p lang-cli --test native_cli nullable_when_copyable` | **10/10 通过**（4.31s，含新增 `string_when_supports_if_and_when_expr_candidates_on_both_entries`）。 |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（47.90s）；`string_when.rs` 451 行、`subset/named_route/when.rs` 701 行、`nullable_when_copyable.rs` 481 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

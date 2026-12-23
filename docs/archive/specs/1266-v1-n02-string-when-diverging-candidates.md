# SPEC-1266：String `when` 直接 diverging 候选准入

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 String `when` 分支 diverging 候选（`return`、`error` 等 `Nothing` 表达式）清理与准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-batch17@deb39a009` |
| 代码提交 | `3002e87f9` |
| 所属 Phase | 2、3、4 |
| 路线图 | [N02](../../roadmap/by-stage.md) |
| 规范 | [Guide 06](../../guide/06-blocks-control-flow.md) |

## 范围

1. 在 `crates/lang-frontend/src/ownership_checking/compilation_unit/dataflow/drop_planner/string_when.rs` 新增 `StringWhenCandidate::Diverging(ExpressionId)`：准入 `expression_falls_through == Some(false)` 的候选；在 `try_string_when` 中求值后直接终止后续未达候选；在 `required_string_when_drops` 中遇到首个 diverging 候选即 `break` 并跳过不可达的 `WhenAlternativeNoMatch` 必选 drop。
2. 在 `crates/lang-codegen/src/ssa/refine/subset/named_route/when.rs` 的 `string_when_candidate` 中同步准入 `expression_falls_through == Some(false) && self.expression(expression)`。
3. 在 `crates/lang-cli/tests/native_cli/nullable_when_copyable.rs` 新增 `string_when_supports_direct_diverging_candidates_on_both_entries`，覆盖非空 `String` 与可空 `String?` 主语下的直接 `return` 候选（单文件与项目双入口）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `cargo test -p lang-cli --test native_cli nullable_when_copyable` | **12/12 通过**（6.59s，含新增 `string_when_supports_direct_diverging_candidates_on_both_entries`）。 |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（44.99s）；`string_when.rs` 471 行、`subset/named_route/when.rs` 708 行、`nullable_when_copyable.rs` 543 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

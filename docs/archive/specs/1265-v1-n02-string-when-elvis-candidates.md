# SPEC-1265：String `when` 的 Elvis 候选准入

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 String `when` 分支 Elvis 候选与 `elvis/position.rs` 条件位置准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-batch17@c155e6cfc` |
| 代码提交 | `4ac92f407` |
| 所属 Phase | 2、3、4 |
| 路线图 | [N02](../../roadmap/by-stage.md)、[N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 06](../../guide/06-blocks-control-flow.md) |

## 范围

1. 在 `crates/lang-frontend/src/ownership_checking/compilation_unit/dataflow/drop_planner/string_when.rs` 的 `string_when_candidates` 中，将 `BinaryOperator::Elvis` 并入 `BinaryOperator::Add` 的候选准入门控。
2. 在 `crates/lang-codegen/src/ssa/refine/subset/named_route/when.rs` 的 `string_when_candidate` 中同步将 `BinaryOperator::Elvis` 并入 `BinaryOperator::Add` 的候选准入门控。
3. 在 `crates/lang-codegen/src/ssa/refine/elvis/position.rs` 新增 `when_entry_condition_value`，并在 `top_level_value` 与 `expr_body_position` 的 `Expression::When` 分支中准入 `WhenCondition::Expression(candidate)`（经 `value_or_elvis_chain` 递归检查）。
4. 在 `crates/lang-cli/tests/native_cli/nullable_when_copyable.rs` 新增 `string_when_supports_elvis_and_if_diverging_candidates_on_both_entries`，覆盖非空 `String` 与可空 `String?` 主语下的 `opt(flag) ?: "fallback"` 以及 `if (flag) boom("hit") else "b"` 非 diverging 路径（单文件与项目双入口）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `cargo test -p lang-cli --test native_cli nullable_when_copyable` | **11/11 通过**（4.54s，含新增 `string_when_supports_elvis_and_if_diverging_candidates_on_both_entries`）。 |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（42.34s）；`string_when.rs` 453 行、`subset/named_route/when.rs` 703 行、`elvis/position.rs` 919 行、`nullable_when_copyable.rs` 515 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

# SPEC-1262：String `when` 非字面量 `+` 拼接候选准入

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 String `when` 分支候选准入与临时值清理时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@b51280838` |
| 代码提交 | `1ccaa10b4` |
| 所属 Phase | 2、3、4 |
| 路线图 | [N02](../../roadmap/by-stage.md) |
| 规范 | [Guide 06](../../guide/06-blocks-control-flow.md) |

## 范围

1. 在 `crates/lang-frontend/src/ownership_checking/compilation_unit/dataflow/drop_planner/string_when.rs` 移除 `is_plain_string_literal_concat`，将 `string_when_candidates` 中的 `Expression::Binary { operator: BinaryOperator::Add, .. }` 放宽至与 `Expression::String { .. } | Expression::Call { .. }` 相同的准入门控（`is_string_expression && is_move_only_temporary && expression_falls_through != Some(false)`）。
2. 在 `crates/lang-codegen/src/ssa/refine/subset/named_route/when.rs` 移除 `is_plain_string_literal_concat`，将 `string_when_candidate` 中的 `Expression::Binary { operator: BinaryOperator::Add, .. }` 放宽至与 `Expression::Call { .. }` 相同的准入门控（类型为 `BuiltinType::String` 且子表达式可精化）。
3. 在 `crates/lang-cli/tests/native_cli/nullable_when_copyable.rs` 新增 `string_when_supports_non_literal_concat_candidates_on_both_entries`，覆盖非空 `String` 与可空 `String?` 主语下的 `prefix + "-a"`、`prefix + suffix("-b")` 与 `suffix("pre-") + "c"`（单文件与项目双入口）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `cargo test -p lang-cli --test native_cli nullable_when_copyable` | **8/8 通过**（8.47s，含新增 `string_when_supports_non_literal_concat_candidates_on_both_entries`）。 |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（2m 24s）；`string_when.rs` 446 行、`when.rs` 672 行、`nullable_when_copyable.rs` 410 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

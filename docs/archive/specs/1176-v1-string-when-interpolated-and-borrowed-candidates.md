# SPEC-1176：`String` / `String?` `when` 支持插值字符串与借用形参候选

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `String` / `String?` `when` 候选准入与比较生命周期时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@e136763fd`（`feature/v1-1175-batch`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [N02](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 放宽前端 `DropPlanner::string_when_candidates`（`crates/lang-frontend/src/ownership_checking/compilation_unit/dataflow/drop_planner/string_when.rs`）：
   - 允许 `String`（非空）与 `String?`（可空）主体使用共享借用 `String` 形参作为 `when` 候选（移除原有 `nullable &&` 限制）。
   - 允许 `Expression::String` 插值模板候选（仅要求 `expression_falls_through != Some(false)`，继续走 `WhenComparisonCompleted` 临时值清理点）。
2. 放宽后端 `Checker::string_when_candidate`（`crates/lang-codegen/src/ssa/refine/subset/named_route/when.rs`）以匹配上述两类候选；`build/when.rs` 已有的 `StringEqual` 与 `drops(completed)` 路径无需改动。
3. 在 `crates/lang-cli/tests/native_cli/nullable_subject_join.rs` 新增 `string_when_accepts_interpolated_and_borrowed_candidates`（覆盖单文件与项目双入口）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `native_cli` 的 [nullable_subject_join](../../../crates/lang-cli/tests/native_cli/nullable_subject_join.rs) | 16/17 通过；1 项（`nullable_string_when_releases_dynamic_values_on_both_entries`）因沙箱禁止 `/usr/bin/leaks` 获取 task port 受阻。新增 `string_when_accepts_interpolated_and_borrowed_candidates` **通过**（3.58s）。 |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（2m 33s）；`string_when.rs` 444 行、`subset/named_route/when.rs` 586 行、`nullable_subject_join.rs` 511 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试、`cargo test -p lang-frontend string_when`（编译耗时中止）及远端 Linux CI / ASan / LSan。

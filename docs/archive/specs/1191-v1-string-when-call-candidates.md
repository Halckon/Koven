# SPEC-1191：`String` / `String?` `when` 支持函数与方法调用候选

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `String` / `String?` `when` 计算候选准入与临时值清理时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@e136763fd`（`feature/v1-1175-batch`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [N02](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 放宽前端 `DropPlanner::string_when_candidates`（`crates/lang-frontend/src/ownership_checking/compilation_unit/dataflow/drop_planner/string_when.rs`）：允许返回 `String`、非发散的 `Expression::Call`（含方法调用）候选，复用既有 `WhenComparisonCompleted` 临时值清理点。
2. 放宽后端 `Checker::string_when_candidate`（`crates/lang-codegen/src/ssa/refine/subset/named_route/when.rs`）以匹配返回 `String` 的 `Expression::Call` 候选；`build/when.rs` 已有的 `StringEqual` 与 `drops(completed)` 路径无需改动。
3. 在 `crates/lang-cli/tests/native_cli/nullable_subject_join.rs` 新增 `string_when_accepts_call_candidates`（覆盖 `make("ok")` 与 `y.clone()`，单文件与项目双入口）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `nullable_subject_join::string_when_accepts_call_candidates` | **1/1 通过**（2.77s，单文件与项目双入口）。 |
| 现有边界回归 | `nullable_subject_join::nullable_string_when_does_not_defer_unused_computed_selectors` | **1/1 通过**（2.75s）。 |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（1m 54s）；`string_when.rs` 444 行、`subset/named_route/when.rs` 591 行、`nullable_subject_join.rs` 539 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

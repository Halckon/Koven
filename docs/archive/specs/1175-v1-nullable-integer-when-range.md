# SPEC-1175：可空整数 `when` 主体支持 `in` / `!in` 区间条件

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护可空整数 `when` 主体的 `in`/`!in` 区间条件准入与降级时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@e136763fd`（`feature/v1-1175-batch`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [N02](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 在 `crates/lang-codegen/src/ssa/refine/subset/named_route/when.rs` 的 `WhenCondition::Contains` 分支中，当 `nullable_scalar` 为真且 `nullable_inner` 为整数类型时放行 `range_condition`。
2. 在 `crates/lang-codegen/src/ssa/refine/build/when.rs` 中将 `range_condition` 迁至 `build/when/nullable.rs`（移除未使用的 `IntegerRangeOperationKind` 导入），并为 `WhenSubject::CopyableNullable` 分派 `WhenCondition::Contains`（`in` / `!in`）。
3. 在 `crates/lang-codegen/src/ssa/refine/build/when/nullable.rs` 中新增 `eval_range_bounds`、`emit_range_compare`、`range_condition` 与 `copyable_nullable_range_condition`：即使可空主体为 `null` 也按源码顺序求值上下界端点，再按存在位分派到区间比较或未命中边（支持 `InlineNullable` 与 `map_results` 两种可空表示），并在存在边上记录窄化。
4. 在 `crates/lang-cli/tests/native_cli/nullable_when_copyable.rs` 中新增 `nullable_integer_when_supports_in_and_not_in_ranges`，覆盖 `Int?` 的 `in 1..5`、`in 6..<10`、`!in 1..5`、`null` 与副作用求值顺序。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `native_cli` 的 [nullable_when_copyable](../../../crates/lang-cli/tests/native_cli/nullable_when_copyable.rs) | 全套 **3/3 通过**（3.74s，含新增 `nullable_integer_when_supports_in_and_not_in_ranges`，单文件与项目双入口）。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（1m 36s）；`subset/named_route/when.rs` 592 行、`build/when.rs` 946 行、`build/when/nullable.rs` 531 行、`nullable_when_copyable.rs` 185 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或 Linux ASan/LSan 门禁。

# SPEC-1151：可空整数 `when` 主体的 `in`/`!in` Range 成员条件

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护可空 Copyable 标量 `when` 主体或 `in`/`!in` Range 条件准入与 lowering 时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@ff22b4509`（`feature/v1-1148-batch`，接续 SPEC-1150） |
| 所属 Phase | 4、5 |
| 路线图 | [N02](../../roadmap/by-stage.md) |
| 规范 | [Guide 06](../../guide/06-blocks-control-flow.md) |

## 范围

1. 在 `crates/lang-codegen/src/ssa/refine/subset/named_route/when.rs` 的 `subject_when` 中，允许可空 Copyable 整数主体使用 `WhenCondition::Contains`（通过 `self.range_condition(*expression, nullable_inner.unwrap_or(subject_type))` 维持仅整数类型可用的既有边界）。
2. 将 `range_condition` 从 `crates/lang-codegen/src/ssa/refine/build/when.rs` 迁至 `crates/lang-codegen/src/ssa/refine/build/when/nullable.rs` 并拆出 `eval_range_bounds` / `emit_range_compare`，新增 `copyable_nullable_range_condition`，同时支持：
   - 已有 `null` 分支后的 `in`/`!in`（直接复用 `payload_on_miss`）；
   - `null` 分支之前或无 `null` 分支时的 `in`/`!in`（先按源序求值区间两端，再分支判断存在位，缺值直达 `outside`，有值提取载荷比较区间）。
   - 同时移除 `build/when.rs` 中未使用的 `IntegerRangeOperationKind` 导入，使其行数由 997 降至 955 行。
3. 在 `crates/lang-cli/tests/native_cli/nullable_when_copyable.rs` 中新增 `nullable_integer_when_supports_range_membership_conditions`，覆盖 `afterNull`、`beforeNull`、`negatedRange`（`Long?` `!in`）以及 `null` 主体下的区间端点求值顺序。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `native_cli` 的 [nullable_when_copyable](../../../crates/lang-cli/tests/native_cli/nullable_when_copyable.rs) | **3/3 通过**（4.39s，含新增 `nullable_integer_when_supports_range_membership_conditions`）。 |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（59.16s）；`when.rs`（route）592 行、`build/when.rs` 955 行、`nullable.rs` 539 行、`nullable_when_copyable.rs` 180 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或 Linux ASan/LSan 门禁。

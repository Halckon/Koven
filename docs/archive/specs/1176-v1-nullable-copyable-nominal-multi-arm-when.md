# SPEC-1176：可空 Copyable value class 与 enum class 多分支等值 when

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护可空 Copyable 名义类型（`value class?`、`enum class?`）多分支等值 `when` 准入与结构判等降级时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-1145-batch@62805eb91`（接续 SPEC-1148） |
| 所属 Phase | 4、5 |
| 路线图 | [N02](../../roadmap/by-stage.md) |
| 规范 | [Guide 06](../../guide/06-blocks-control-flow.md)、[Guide 09](../../guide/09-nullability-errors.md) |

## 范围

1. 在 `ssa/refine/nullable_when.rs` 的 `nullable_scalar_inner` 中接纳满足 `ValueEquality::nominal` 的 Copyable `value class` 与 `enum class`。
2. 在 `ssa/refine/subset/named_route/when.rs` 中放通可空 Copyable 枚举的 `case_value_condition` 选择器与详尽性收口（`closed_after.is_some()`）。
3. 将 `build/value.rs` 的 `branch_value_equality` 设为 `pub(super)`，并在 `build/when/nullable.rs` 新增 `branch_payload_equality_for` 统一在 `copyable_nullable_when_branch` 与 `branch_copied_selector` 中复用名义结构判等，保持 `build/when.rs` 不增行。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `native_cli` 的 [nullable_when_copyable](../../../crates/lang-cli/tests/native_cli/nullable_when_copyable.rs) | 3 项全部通过（含新增 `Score?`/`Color?` 多分支等值与 `null` 首/中分支顺序）。 |
| 代码生成单元测试 | `lang-codegen` 的 `nullable_when` | 115 项通过。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | 0 警告通过；全部修改文件 ≤ 1000 行。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或 Linux ASan/LSan 门禁。

# SPEC-1144：浮点与可空浮点（Float?/Double?）多分支等值 when

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `Float`/`Double` 及 `Float?`/`Double?` 主体的多分支等值 `when` 准入与语义时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `main@aaefbdff1`，接续 SPEC-1143 (`ed40a8eab`) |
| 所属 Phase | 4、5 |
| 路线图 | [N02](../../roadmap/by-stage.md) |
| 规范 | [Guide 06](../../guide/06-blocks-control-flow.md)、[Guide 09](../../guide/09-nullability-errors.md) |

## 范围

1. 在 `ssa::refine::nullable_when` 的 `RefineInputs::nullable_scalar_inner` 中放通浮点内建类型（`Float`、`Double`），使其与 `Checker::nullable_scalar_inner` 保持一致。
2. 在 `ssa::refine::subset::named_route::when::subject_when` 中接纳 `Float`/`Double`（含经 `nullable_scalar_inner` 解包后的 `Float?`/`Double?`）作为多分支等值 `when` 主体，同时保持 `WhenCondition::Contains` 区间条件仅限整数类型而不向浮点开放。
3. 覆盖 `null`、正负浮点字面量、计算候选表达式、非空 `else` 分支窄化、无 `else` 的语句位置、IEEE-754 `-0.0 == 0.0` 与 `NaN != NaN` 语义，以及主体为 `null` 时位于 `null` 分支之前的候选表达式按序求值副作用。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| SSA 路由与降级 | `lang-codegen` 的 [nullable_when](../../../crates/lang-codegen/src/ssa/refine_subset_tests/nullable_when.rs) | 15 项通过，验证 `Double?`、`Float?`、语句位置 `Double?` 及非空 `Double` 多分支等值 `when` 全部经 Refine 路由并通过 SSA 验证。 |
| 原生双入口执行 | `native_cli` 的 [nullable_when_copyable](../../../crates/lang-cli/tests/native_cli/nullable_when_copyable.rs) | 2 项通过，单文件与项目双入口验证 `Double?`/`Float?`/`Double` 多分支等值、IEEE-754 `-0.0`/`NaN` 与 `null` 主体下的前序候选副作用。 |
| 格式与静态检查 | `cargo fmt`、`cargo clippy --locked --offline -p lang-codegen -p lang-cli --lib --tests -- -D warnings` | 0 警告通过；全部修改文件 ≤ 1000 行（`nullable_when.rs` 681 行、`named_route/when.rs` 590 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或 Linux ASan/LSan 门禁。

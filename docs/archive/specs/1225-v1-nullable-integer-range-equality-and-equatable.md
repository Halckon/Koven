# SPEC-1225：`IntRange?` 与 `LongRange?` 的直接 `==`/`!=` 与泛型 `<T : Equatable>` 上界

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `is_equatable_type` 与 `ValueEquality::nominal` 对可空整数区间的等值比较与能力上界准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@18935c3de`（`feature/v1-l1-batch11`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [L1](../../roadmap/by-stage.md)、[N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md)、[Guide 09](../../guide/09-nullability-errors.md) |

## 范围

1. 在 `crates/lang-frontend/src/type_checking/compilation_unit/hashability.rs` 的 `is_equatable_type` 中，对 `UnitTypeKind::Nullable(inner)` 额外放行 `BuiltinType::IntRange | BuiltinType::LongRange`（接续 `SPEC-1224` 的内联可空布局）。
2. 在 `crates/lang-codegen/src/ssa/refine/value_equality.rs` 的 `ValueEquality::nominal` 中，允许 `UnitTypeKind::Nullable(inner)` 的 `inner` 为 `BuiltinType::IntRange | BuiltinType::LongRange`，复用既有的 `ValueEquality::Nullable` 与 `ValueEquality::Range` 降级路径。
3. 在 `crates/lang-cli/tests/native_cli/equality_capability.rs` 新增 `nullable_integer_range_equality_and_equatable_bound_work`，经 `super::assert_both_native_entries` 覆盖 `IntRange?` 与 `LongRange?` 的直接 `==`/`!=` 与 `<T : Equatable>` 泛型比较。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli equality_capability::` | **7/7 通过**（4.44s），含新增 `nullable_integer_range_equality_and_equatable_bound_work`。 |
| 前端能力测试 | `cargo test -p lang-frontend equatab` | **exit 0**（通过）。 |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（1m 14s）；改动文件 `hashability.rs` 577 行、`value_equality.rs` 231 行、`equality_capability.rs` 196 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

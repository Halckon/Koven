# SPEC-1222：可空 Copyable `value class` 与 `enum class` 的直接 `==` / `!=` 降级

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `ValueEquality::nominal` 对可空 Copyable 具名值类型等值比较准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@18935c3de`（`feature/v1-l1-batch11`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [L1](../../roadmap/by-stage.md)、[N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 在 `crates/lang-codegen/src/ssa/refine/value_equality.rs` 的 `ValueEquality::nominal` 中，除非空 `UnitTypeKind::Nominal { .. }` 外放行 `UnitTypeKind::Nullable(inner)` 且 `inner` 为 `UnitTypeKind::Nominal { .. }` 的情形，复用既有 `ValueEquality::Nullable` 与 `copyable_nullable_when_branch`。
2. 在 `crates/lang-cli/tests/native_cli/equality_capability.rs` 新增 `nullable_copyable_value_and_enum_direct_equality_work`，经 `super::assert_both_native_entries` 覆盖可空 Copyable `value class`（`Point?`）与 `enum class`（`Color?`）的 `==` / `!=`（含 `null == null`、相等/不等非空值、`null == value`）。
3. 说明：本片未放行 `IntRange?` / `Unit?`（实测 `val r1: IntRange? = 1..3` 仍触发 `UnsupportedNode`，已收窄排除）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli equality_capability::` | **4/4 通过**（3.74s），含新增 `nullable_copyable_value_and_enum_direct_equality_work`。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（1m 32s）；改动文件 `value_equality.rs` 225 行、`equality_capability.rs` 113 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

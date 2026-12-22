# SPEC-1223：可空 Copyable `value class` 与 `enum class` 满足泛型 `<T : Equatable>` 上界

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `is_equatable_type` 对可空 Copyable 具名值类型的 `<T : Equatable>` 上界准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@18935c3de`（`feature/v1-l1-batch11`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [L1](../../roadmap/by-stage.md)、[N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 在 `crates/lang-frontend/src/type_checking/compilation_unit/hashability.rs` 的 `is_equatable_type` 中，在原有内建可空类型（整数、`Boolean`、`Char`、`Float`、`Double`、`String`）之外，放行 `UnitTypeKind::Nullable(inner)` 且 `inner` 为 `UnitTypeKind::Nominal { .. }`、`copyability(*inner) == Copyability::Copyable` 并满足 `supports_structural_capability(..., Capability::Equatable)` 的情形（接续 `SPEC-1222` 的原生降级）。
2. 在 `crates/lang-cli/tests/native_cli/equality_capability.rs` 新增 `nullable_copyable_value_and_enum_satisfy_equatable_bound`，经 `super::assert_both_native_entries` 覆盖 `<T : Equatable>` 下 `Point?` 与 `Color?` 的 `==` / `!=`。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli equality_capability::` | **5/5 通过**（5.30s），含新增 `nullable_copyable_value_and_enum_satisfy_equatable_bound`。 |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（1m 16s）；改动文件 `hashability.rs` 575 行、`equality_capability.rs` 146 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

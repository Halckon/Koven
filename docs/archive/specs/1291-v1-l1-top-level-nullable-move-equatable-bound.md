# SPEC-1291：顶层可空 MoveOnly 值类满足 `Equatable` 上界

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `hashability.rs` 的 `is_equatable_type` 对顶层可空 MoveOnly `value class?` 准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-batch20@579b23163` |
| 所属 Phase | 2、3、4 |
| 路线图 | [L1](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 根因：`hashability.rs` 的 `is_equatable_type` 在 `UnitTypeKind::Nullable(inner)` 的 `UnitTypeKind::Nominal` 分支中仅放行 `copyability(*inner) == Copyability::Copyable`，导致 `Tag?`、`Holder?` 等顶层可空 MoveOnly 值类虽已在 `SPEC-1288` 支持原生 `==`/`!=` 降低，却在传给 `T: Equatable` 泛型函数时报 `L0161: type argument does not satisfy its Equatable bound`。
2. 实现：在 `crates/lang-frontend/src/type_checking/compilation_unit/hashability.rs` 中，于 `is_equatable_type` 的 `UnitTypeKind::Nullable(inner)` → `UnitTypeKind::Nominal` 分支放行 `move_only_value_class`（非 `Copyable` 且 `NominalKind::ValueClass`），仍须通过 `supports_structural_capability(..., Capability::Equatable)`；不放宽 `Hashable` 或顶层可空 MoveOnly `enum class?`。
3. 回归测试（`crates/lang-cli/tests/native_cli/equality_capability.rs`）：新增 `top_level_nullable_move_only_value_class_satisfies_equatable_bound`，覆盖 `eq<T: Equatable>` 调用 `Tag?` 与 `Holder?` 的等值、不等值与 `null` 比较（使用显式可空局部变量）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli equality_capability` | **25/25 通过**（10.26s，含新增 `top_level_nullable_move_only_value_class_satisfies_equatable_bound`）。 |
| 文件行数门禁 | `wc -l`（改动 `.rs` 文件） | `hashability.rs` 757、`equality_capability.rs` 731（均 ≤ 1000）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

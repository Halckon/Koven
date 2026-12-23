# SPEC-1304：含 `String?` 或可空 MoveOnly 值类字段的 MoveOnly 类型满足 `Equatable` 上界

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `hashability.rs` 的 `supports_structural_capability` 对 MoveOnly 可空字段 `Equatable` 准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-batch20@b460c3eef` |
| 所属 Phase | 2、3、4 |
| 路线图 | [L1](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 根因：`hashability.rs` 的 `supports_structural_capability` 在 `UnitTypeKind::Nullable(inner)` 分支中既未包含 `PayloadContext::MoveOnlyEnum`，又要求 `*copyable_equality` 且未放行 `BuiltinType::String`，导致 `User(String, String?)`、`Holder(Tag?)`、`Entry.Label(String?)` 虽已在 `SPEC-1300/1287/1289` 支持原生借用相等性降低，却在前端报 `L0161: type argument does not satisfy its Equatable bound`。
2. 实现：在 `crates/lang-frontend/src/type_checking/compilation_unit/hashability.rs` 中仅针对 `capability == Capability::Equatable` 放行 `PayloadContext::MoveOnlyEnum` 下的 `String?` 以及 `PayloadContext::ValueClass | Enum | MoveOnlyEnum` 下的 `String?` 与 `ValueClass` 载荷的 `Tag?`（不放宽 `Hashable`）。
3. 回归测试（`crates/lang-cli/tests/native_cli/equality_capability.rs`）：新增 `move_only_nullable_string_and_value_class_satisfy_equatable_bound`，覆盖双入口 `eq<T: Equatable>` 调用 `User(String, String?)`、`Holder(Tag?)` 与 `Entry.Label(String?)`。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli equality_capability` | **24/24 通过**（11.61s，含新增 `move_only_nullable_string_and_value_class_satisfy_equatable_bound`）。 |
| 文件行数门禁 | `wc -l`（改动 `.rs` 文件） | `hashability.rs` 754、`equality_capability.rs` 705（均 ≤ 1000）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

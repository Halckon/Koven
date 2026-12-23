# SPEC-1276：L1 闭合泛型枚举非泛型值类载荷 Map 键

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护闭合泛型 `enum class` 承载非泛型 `Copyable` `value class` payload 的哈希准入与原生降级时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@b51280838` |
| 代码提交 | `0bb434bcb` |
| 所属 Phase | 2、3、4、5 |
| 路线图 | [L1](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md)、[Guide 12](../../guide/12-collections-destructuring.md) |

## 范围

1. 在 `crates/lang-codegen/src/ssa/refine/subset/tagged.rs` 移除 `copyable_enum_value_payload` 外层多余的 `signature.type_parameters().is_empty()` 限制（`copyable_enum_value_payload` 已要求载荷为非泛型 `Copyable` 值类且仅含受支持标量/范围/可空标量字段）。
2. 在 `crates/lang-frontend/src/type_checking/compilation_unit/hashability.rs` 的 `WorkItem::Nominal` 根枚举分支（`*is_root && capability == Capability::Hashable`）放行字段均为 `enum_scalar` 或 `IntRange`/`LongRange` 的非泛型 `value class` payload，保持 `Key<BadDouble>`、`Key<Inner<T>>`、`Key<InnerEnum>` 继续报 `L0161`。
3. 在 `crates/lang-frontend/tests/type_map/generic_enum_keys.rs` 新增 `Key<Tag>` 正例并在 `concrete_generic_enum_keys_reject_unsupported_payloads` 中补充 `Key<Bad>` 负例；在 `crates/lang-cli/tests/native_cli/structural_map_keys.rs` 新增 `concrete_generic_enum_keys_with_value_class_payloads_work_on_both_entries`。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 前端准入 | `cargo test -p lang-frontend --test type_map` | **57/57 通过**（0.05s）。 |
| 原生双入口执行 | `cargo test -p lang-cli --test native_cli structural_map_keys` | **17/17 通过**（6.95s，含新增 `concrete_generic_enum_keys_with_value_class_payloads_work_on_both_entries`）。 |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（43.79s）；`tagged.rs` 567 行、`hashability.rs` 683 行、`generic_enum_keys.rs` 250 行、`structural_map_keys.rs` 510 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

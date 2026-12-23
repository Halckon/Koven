# SPEC-1257：值类内嵌 Copyable 枚举的 Range 与可空 Range 载荷满足 Equatable 上界

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `hashability.rs` 对 `PayloadContext::EmbeddedEnum` 中 `IntRange` / `LongRange` 及其可空形式的 `Equatable` 上界准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@5b983eb29`（`feature/v1-n08-batch16`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [L1](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 根因：后端已支持值类内嵌 Copyable 枚举直接携带 `IntRange` / `LongRange` 与 `IntRange?` / `LongRange?` 的直接 `==` 比较，但前端 `hashability.rs` 的 `PayloadContext::EmbeddedEnum` 在 `*copyable_equality` 下仍拒绝这些类型，导致 `<T: Equatable>` 报 `L0161`。
2. 修复：
   - `crates/lang-frontend/src/type_checking/compilation_unit/hashability.rs`：
     - 在 `PayloadContext::EmbeddedEnum` 分支允许 `BuiltinType::IntRange | BuiltinType::LongRange`（仅 `*copyable_equality`）。
     - 在 `UnitTypeKind::Nullable(inner)` 分支移除 `context != PayloadContext::EmbeddedEnum` 限制（仍受 `*copyable_equality` 门禁保护，不扩大 `Hashable` / `Map` 键范围）。
3. 回归测试（`crates/lang-cli/tests/native_cli/equality_capability.rs`）：新增 `value_class_embedded_enum_range_and_nullable_range_satisfy_equatable`。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli equality_capability` | **15/15 通过**（10.49s），含新增 `value_class_embedded_enum_range_and_nullable_range_satisfy_equatable`。 |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-cli --tests -- -D warnings` | **0 警告通过**（29.81s）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

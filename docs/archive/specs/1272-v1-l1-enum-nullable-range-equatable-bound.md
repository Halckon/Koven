# SPEC-1272：Copyable 枚举载荷与内联值类字段的可空 Range 满足 Equatable 上界

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `hashability.rs` 对枚举载荷与内联值类字段中可空 `IntRange?` / `LongRange?` 的 `Equatable` 上界准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@5b983eb29`（`feature/v1-n08-batch16`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [L1](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 根因：`SPEC-1268` 在后端 `tagged.rs` 与 `value_equality.rs` 放通了 Copyable 枚举载荷与内联值类字段中的可空 `IntRange?` / `LongRange?`，但前端 `hashability.rs` 的 `supports_structural_capability` 在 `PayloadContext::Enum` 及其内联 `ValueClass` 字段里仍拒绝 `Nullable(IntRange | LongRange)`，导致满足 `<T: Equatable>` 泛型上界失败。
2. 修复：
   - `crates/lang-frontend/src/type_checking/compilation_unit/hashability.rs`：在 `context != PayloadContext::EmbeddedEnum` 的 `UnitTypeKind::Nullable(inner)` 分支，以及 `PayloadContext::Enum` / `PayloadContext::EmbeddedEnum` 的内联 `ValueClass` 字段分支中允许 `BuiltinType::IntRange | BuiltinType::LongRange`。
3. 回归测试（`crates/lang-cli/tests/native_cli/equality_capability.rs`）：新增 `enum_nullable_range_payload_satisfies_equatable_bound`。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli equality_capability` | **12/12 通过**（5.51s），含新增 `enum_nullable_range_payload_satisfies_equatable_bound`。 |
| 前端单测 | `cargo test -p lang-frontend --lib equatable` | 0 个匹配测试（0.00s，退出码 0）。 |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-cli --tests -- -D warnings` | **0 警告通过**（46.13s）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

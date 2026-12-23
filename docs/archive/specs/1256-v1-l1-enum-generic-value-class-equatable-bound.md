# SPEC-1256：Copyable 枚举载荷中的封闭泛型值类满足 Equatable 上界

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `hashability.rs` 对枚举载荷中封闭泛型 `value class` 的 `Equatable` 上界准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@5b983eb29`（`feature/v1-n08-batch16`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [L1](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 根因：`SPEC-1252` 在后端放通了 Copyable 枚举载荷中的封闭泛型 `value class`（`Box1<Int>`、`Box1<IntRange?>`、`Box1<Box1<Int>>`），但前端 `hashability.rs` 的 `supports_structural_capability` 仅允许 `field == ty` 的根泛型枚举进入 `WorkItem::Nominal`，拒绝枚举载荷内的非根封闭泛型值类。
2. 修复：
   - `crates/lang-frontend/src/type_checking/compilation_unit/hashability.rs`：
     - 在 `WorkItem::Nominal` 中新增 `is_enum_value_class` 条件，允许 `PayloadContext::Enum` 且 `*copyable_equality` 时展开非根 `NominalKind::ValueClass`。
     - 在 `UnitTypeKind::Nominal` 中允许 `PayloadContext::Enum` 内的 Copyable 封闭泛型 `ValueClass` 载荷推入 `WorkItem::Nominal`。
3. 回归测试（`crates/lang-cli/tests/native_cli/equality_capability.rs`）：新增 `enum_generic_value_class_payload_satisfies_equatable_bound`。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli equality_capability` | **14/14 通过**（10.34s），含新增 `enum_generic_value_class_payload_satisfies_equatable_bound`。 |
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli value_class_equality` | **30/30 通过**（36.66s）。 |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-cli --tests -- -D warnings` | **0 警告通过**（38.94s）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

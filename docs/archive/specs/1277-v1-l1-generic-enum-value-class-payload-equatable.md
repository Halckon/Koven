# SPEC-1277：闭合泛型 Copyable 枚举支持 Copyable 值类与可空值类载荷及 Equatable 上界

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `subset/tagged.rs` 与 `hashability.rs` 对闭合泛型 Copyable `enum class` 携带 `value class` 与可空 `value class` 载荷的准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@5b983eb29`（`feature/v1-n08-batch16`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [L1](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 根因：`subset/tagged.rs` 的 `copyable_enum_type_seen` 中 `inline_value_payloads = signature.type_parameters().is_empty()` 拒绝了闭合泛型 Copyable 枚举（如 `BoxE<P>`、`BoxE<P?>`）的 `value class` 与可空 `value class` 载荷，且前端 `hashability.rs` 的 `WorkItem::Nominal` 展开 `NominalKind::EnumClass` 时也拒绝了 `value_payload`。
2. 修复：
   - `crates/lang-codegen/src/ssa/refine/subset/tagged.rs`：移除 `inline_value_payloads` 门禁，允许已具现化且经 `copyable_enum_value_payload` 校验的 Copyable 值类与可空值类载荷。
   - `crates/lang-frontend/src/type_checking/compilation_unit/hashability.rs`：在 `WorkItem::Nominal` 展开 `NominalKind::EnumClass` 时（仅 `*copyable_equality`），将 Copyable `value class` 与可空 `value class` 载荷推入工作队列继续校验（不扩大 `Hashable` / `Map` 键范围）。
3. 回归测试（`crates/lang-cli/tests/native_cli/equality_capability.rs`）：新增 `closed_generic_enum_value_class_payload_satisfies_equatable`。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli equality_capability` | **17/17 通过**（9.96s），含新增 `closed_generic_enum_value_class_payload_satisfies_equatable`。 |
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli value_class_equality` | **30/30 通过**（21.33s）。 |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

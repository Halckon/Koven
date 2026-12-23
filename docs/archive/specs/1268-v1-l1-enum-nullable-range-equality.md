# SPEC-1268：Copyable 枚举载荷与内联值类字段支持可空 `IntRange?` / `LongRange?` 构造与相等性

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `tagged.rs` 与 `ValueEquality::enum_payload` 对可空 Range 枚举载荷的准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@5b983eb29`（`feature/v1-n08-batch16`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [L1](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 根因：`crates/lang-codegen/src/ssa/refine/subset/tagged.rs` 与 `crates/lang-codegen/src/ssa/refine/value_equality.rs` 在检查 Copyable 枚举载荷及其内联值类字段的 `Nullable(inner)` 时仅允许 `Scalar`，导致 `IntRange?` / `LongRange?` 在构造与 `==`/`!=` 阶段均报 `UnsupportedNode`。
2. 修复：
   - `crates/lang-codegen/src/ssa/refine/subset/tagged.rs`：在 `copyable_enum_type_seen` 与 `copyable_enum_value_payload` 的 `Nullable(inner)` 分支放通 `self.range_type(*inner)`。
   - `crates/lang-codegen/src/ssa/refine/value_equality.rs`：在 `enum_payload` 与内联值类字段的 `Nullable(inner)` 分支放通 `Self::Range`。
3. 回归测试（`crates/lang-cli/tests/native_cli/value_class_equality.rs`）：新增 `enum_nullable_range_payload_and_inline_value_class_equality_on_both_entries`，覆盖 `IntRange?`、`LongRange?` 及内联值类 `Span(val r: IntRange?)` 双入口。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli value_class_equality` | **29/29 通过**（14.96s），含新增 `enum_nullable_range_payload_and_inline_value_class_equality_on_both_entries`。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（33.49s）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

# SPEC-1271：Copyable 枚举载荷与内联值类字段支持可空值类构造与直接相等性

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `tagged.rs` 与 `ValueEquality` 对枚举载荷与内联值类字段中可空 Copyable 值类 `P?` 的准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@5b983eb29`（`feature/v1-n08-batch16`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [L1](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 根因：`tagged.rs` 与 `value_equality.rs` 在检查 Copyable 枚举载荷及其内联值类字段的 `Nullable(inner)` 分支时仅允许标量与 `Range`，导致 `enum class Tok { Opt(p: P?), W(w: Wrap), End }`（其中 `Wrap(val p: P?, val flag: Boolean)`）报 `UnsupportedNode`。
2. 修复：
   - `crates/lang-codegen/src/ssa/refine/subset/tagged.rs`：在 `copyable_enum_type_seen` 与 `copyable_enum_value_payload` 的 `Nullable(inner)` 分支递归准入 `self.copyable_enum_value_payload(*inner, ...)`。
   - `crates/lang-codegen/src/ssa/refine/value_equality.rs`：在 `enum_payload` 与 `enum_value_class` 的 `Nullable(inner)` 分支递归调用 `Self::enum_value_class` 构造 `Self::Nullable(*inner, Box::new(plan))`。
3. 回归测试（`crates/lang-cli/tests/native_cli/equality_capability.rs`）：新增 `enum_nullable_value_class_payload_equality_on_both_entries`，覆盖 `Tok.Opt(P?)` 与 `Tok.W(Wrap(P?, Boolean))` 双入口直接相等性。
4. 明确边界：前端 `hashability.rs` 的泛型 `<T: Equatable>` 上界矩阵未在本批扩展。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli equality_capability` | **11/11 通过**（4.86s），含新增 `enum_nullable_value_class_payload_equality_on_both_entries`。 |
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli value_class_equality` | **30/30 通过**（16.62s）。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（29.32s）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

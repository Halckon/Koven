# SPEC-1270：Copyable 枚举载荷支持封闭泛型值类构造与直接相等性

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `tagged.rs` 与 `ValueEquality::enum_value_class` 对封闭泛型 Copyable 值类枚举载荷的准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@5b983eb29`（`feature/v1-n08-batch16`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [L1](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 根因：`tagged.rs::copyable_enum_value_payload` 与 `value_equality.rs::enum_value_class` 仍拒绝带类型实参的 `value class`（即便 `value_fields` 与 `resolve_nominal_runtime_field_types` 已支持实参替换），导致 `enum class Tok { B(b: Box1<Int>), P(p: Box1<IntRange?>), N(n: Box1<Box1<Int>>), End }` 在构造与直接 `==`/`!=` 时报 `UnsupportedNode`。
2. 修复：
   - `crates/lang-codegen/src/ssa/refine/subset/tagged.rs`：`copyable_enum_value_payload` 改为校验 `self.value_signature(ty)` 且 `arguments.len() == nominal.type_parameters().len()`。
   - `crates/lang-codegen/src/ssa/refine/value_equality.rs`：`enum_value_class` 改为校验 `arguments.len() == nominal.type_parameters().len()`。
3. 回归测试（`crates/lang-cli/tests/native_cli/equality_capability.rs`）：新增 `enum_generic_value_class_payload_equality_on_both_entries`，覆盖 `Box1<Int>`、`Box1<IntRange?>` 与 `Box1<Box1<Int>>` 双入口直接相等性。
4. 明确边界：前端 `hashability.rs` 对泛型 `<T: Equatable>` 上界仍拒绝含泛型值类载荷的枚举（报 `L0161`），本批不扩大前端上界矩阵。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli equality_capability` | **10/10 通过**（8.97s），含新增 `enum_generic_value_class_payload_equality_on_both_entries`。 |
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli value_class_equality` | **30/30 通过**（35.56s）。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（1m 12s）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

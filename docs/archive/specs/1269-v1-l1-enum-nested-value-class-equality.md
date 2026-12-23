# SPEC-1269：Copyable 枚举载荷支持递归嵌套的非泛型值类构造与相等性

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `tagged.rs` 与 `ValueEquality::enum_value_class` 对嵌套非泛型 Copyable 值类枚举载荷的准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@5b983eb29`（`feature/v1-n08-batch16`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [L1](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 根因：`tagged.rs::copyable_enum_value_payload` 与 `value_equality.rs::enum_payload` 仅允许单层非泛型 Copyable 值类作为枚举载荷，嵌套值类字段会报 `UnsupportedNode`。
2. 修复：
   - `crates/lang-codegen/src/ssa/refine/subset/tagged.rs`：为 `copyable_enum_value_payload` 增加 `active: &mut BTreeSet<UnitTypeId>` 环保护并递归准入非泛型 Copyable 值类字段。
   - `crates/lang-codegen/src/ssa/refine/value_equality.rs`：提取 `ValueEquality::enum_value_class` 辅助函数（带 `active` 环保护），递归构造嵌套非泛型 Copyable 值类字段的相等性计划，不触及已有测试锁定的跨枚举与 `String` 载荷边界。
3. 回归测试（`crates/lang-cli/tests/native_cli/value_class_equality.rs`）：新增 `enum_nested_non_generic_value_class_payload_equality_on_both_entries`，覆盖双入口。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli value_class_equality` | **30/30 通过**（15.97s），含新增 `enum_nested_non_generic_value_class_payload_equality_on_both_entries`。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（26.27s）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

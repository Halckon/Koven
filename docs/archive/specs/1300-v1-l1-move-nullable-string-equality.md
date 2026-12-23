# SPEC-1300：MoveOnly `value class` / `enum class` 的可空 `String?` 字段与载荷支持直接 `==`/`!=`

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `value_equality.rs` 与 `build/value/move_equality.rs` 对含 `String?` 字段/载荷的 MoveOnly 值类与枚举相等性降低时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@1d7141dba`（`feature/v1-batch20`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [L1](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 根因：`ValueEquality::for_move_field` 未处理 `UnitTypeKind::Nullable(String)`，会回落到要求 `Copyable` 的 `for_type` 导致 `UnsupportedNode`；`branch_move_value_equality` 亦未实现 `ValueEquality::Nullable` 分支。
2. 实现：
   - `crates/lang-codegen/src/ssa/refine/value_equality.rs`：在 `for_move_field` 中准入 `UnitTypeKind::Nullable(inner)`（当 `inner` 为 `BuiltinType::String`）。
   - `crates/lang-codegen/src/ssa/refine/build/value/move_equality.rs`：在 `branch_move_value_equality` 新增 `ValueEquality::Nullable` 分派及 `branch_move_nullable_equality`，通过 `RTerm::NullBranch` 在共享借用上区分 `null`/`non-null` 并在全部退出路径对称 `BorrowEnd`。
3. 回归测试（`crates/lang-cli/tests/native_cli/equality_capability.rs`）：新增 `move_only_nullable_string_fields_and_payloads_equality_on_both_entries`，覆盖双入口 `User(String, String?)`、嵌套 `Profile(User, String?)` 及 `enum class Entry { Label(text: String?), Empty }`。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli equality_capability` | **20/20 通过**（13.55s，含新增 `move_only_nullable_string_fields_and_payloads_equality_on_both_entries`）。 |
| 文件行数门禁 | `wc -l`（改动 `.rs` 文件） | `value_equality.rs` 433、`move_equality.rs` 369、`equality_capability.rs` 589（均 ≤ 1000）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

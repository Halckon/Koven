# SPEC-1279：含 `String` 载荷的 MoveOnly `enum class` 支持直接 `==`/`!=`

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `value_equality.rs` 与 `build/value/move_equality.rs` 对含 `String` 载荷的 MoveOnly `enum class` 直接相等性的借用/tag 证明降低时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@5b983eb29`（`feature/v1-n08-batch16`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [L1](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 根因：`ValueEquality::move_value_class` 仅覆盖 `NominalKind::ValueClass`，含 `String` 或嵌套 MoveOnly `value class` 载荷的 `enum class` 直接 `==`/`!=` 无法生成借用相等计划；同时 `build/value.rs` 已有 934 行，且 SSA `borrowed_tag::Proofs::proves` 要求 `SharedTaggedPayloadLoan` 必须紧接在对应 `BorrowedTaggedDiscriminant == variant` 的直接真边块内形成。
2. 实现：
   - `crates/lang-codegen/src/ssa/refine/value_equality.rs`：扩展 `move_value_class`（对 `EnumCase` 归一到根 `EnumClass`）并新增 `inline_move_enum`，在 `for_move_field` 中支持递归嵌套 MoveOnly `enum class` 与 `value class`。
   - `crates/lang-codegen/src/ssa/refine/build/value/move_equality.rs`（自 `build/value.rs` 提取并新增）：实现 `branch_move_value_equality` 的 `ValueEquality::Enum` 分支 `branch_move_enum_equality`；在 `left_matches` 的直接真边块 `test_right` 内立刻借用 `left_place`（不放宽 `verify/borrowed_tag.rs`），在 `right_matches` 不匹配或字段失败/结束路径上对称 `BorrowEnd` 所有借用。
   - `crates/lang-codegen/src/ssa/refine/build/value.rs`：移除内联 `branch_move_value_equality`，引入 `mod move_equality;`（行数降至 835）。
3. 回归测试（`crates/lang-cli/tests/native_cli/equality_capability.rs`）：新增 `move_only_enum_with_string_payload_equality_on_both_entries`（覆盖 `Msg.Text` 局部与临时构造、`Msg.Empty` 空分支、`Msg.Named(Tag, String)` 混合嵌套载荷双入口）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli equality_capability` | **19/19 通过**（15.10s），含新增 `move_only_enum_with_string_payload_equality_on_both_entries`。 |
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli value_class_equality` | **30/30 通过**（25.34s）。 |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（41.12s）。 |
| 行数检查 | 修改/新增 Rust 文件 | `value_equality.rs` 425、`build/value.rs` 835、`move_equality.rs` 267、`equality_capability.rs` 555（均 ≤ 1000）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

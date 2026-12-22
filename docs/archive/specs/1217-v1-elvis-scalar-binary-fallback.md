# SPEC-1217：Copyable 标量 Elvis 支持纯标量算术回退表达式

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 Copyable Elvis 右侧纯标量二元/一元算术回退表达式的准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@18935c3de`（`feature/v1-n04-batch10`） |
| 所属 Phase | 2、4 |
| 路线图 | [L20](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md) |

## 范围

1. 在 `crates/lang-codegen/src/ssa/refine/elvis/position.rs` 新增 `scalar_binary_fallback`，允许 `Add` / `Subtract` / `Multiply` / `Divide` / `Remainder` 顶层二元算术表达式作为 Copyable 标量 Elvis 右侧回退；操作数递归允许纯字面量、名称读取、括号分组、一元 `Plus` / `Minus` 以及同类型嵌套算术二元表达式（递归深度上限 16，分组解包上限 64，且要求表达式具体类型与载荷类型一致且 `expression_falls_through == Some(true)`）。
2. 在 `crates/lang-codegen/src/ssa/refine/elvis.rs` 的右侧候选匹配中接入 `scalar && position::scalar_binary_fallback(inputs, source, payload)`。
3. 在 `crates/lang-cli/tests/native_cli/elvis_value_delivery.rs` 新增 `copyable_elvis_supports_scalar_binary_arithmetic_fallback`，经 `assert_both_native_entries` 覆盖 `a.checkedDiv(b) ?: (a + 1)`、`a.checkedPlus(b) ?: (a - c * 2)` 与 `x ?: (-y + 10)`。
4. 说明：运行时若右侧实际求值时发生有符号整数溢出（例如测试首轮的 `2147483647 * 2 - 1`），仍按语言默认规则触发 `abort: integer overflow in *`，不影响左侧非空时的短路语义。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli elvis_value_delivery::` | **9/9 通过**（4.40s），含新增 `copyable_elvis_supports_scalar_binary_arithmetic_fallback`。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（1m 38s）；改动文件 `elvis.rs` 986 行、`position.rs` 649 行、`elvis_value_delivery.rs` 347 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

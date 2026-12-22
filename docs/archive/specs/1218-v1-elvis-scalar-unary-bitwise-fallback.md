# SPEC-1218：Copyable 标量 Elvis 支持顶层一元正负号与整数位运算回退

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 Copyable Elvis 右侧一元 `+/-` 与整数位运算回退准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@18935c3de`（`feature/v1-n04-batch10`） |
| 所属 Phase | 2、4 |
| 路线图 | [L20](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md) |

## 范围

1. 在 `crates/lang-codegen/src/ssa/refine/elvis/position.rs` 扩展 `scalar_binary_fallback`，在原有 `Add` / `Subtract` / `Multiply` / `Divide` / `Remainder` 基础上新增整数位运算 `Shl` / `Shr` / `Ushr` / `BitwiseAnd` / `BitwiseXor` / `BitwiseOr`，并将顶层匹配放宽至 `PrefixOperator::Minus` / `PrefixOperator::Plus`（例如 `a.checkedDiv(b) ?: (-a)`、`a ?: (b and 7)`、`a ?: ((b shl 1) or 1)`）。
2. 在 `crates/lang-cli/tests/native_cli/elvis_value_delivery.rs` 新增 `copyable_elvis_supports_scalar_unary_and_bitwise_fallbacks`（双入口 `super::assert_both_native_entries`）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli elvis_value_delivery::` | **10/10 通过**（6.28s），含新增 `copyable_elvis_supports_scalar_unary_and_bitwise_fallbacks`。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（37.22s）；改动文件均 ≤ 1000 行。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

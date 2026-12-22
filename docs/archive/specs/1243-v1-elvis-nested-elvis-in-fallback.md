# SPEC-1243：Copyable 标量 Elvis 回退分支内准入嵌套纯标量 Elvis

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `scalar_binary_fallback` 对嵌套 `BinaryOperator::Elvis` 的准入规则时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-n03-batch14@2f42bb8d0`（`feature/v1-n03-batch15`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 根因：`scalar_binary_fallback` 的递归 `operand_ok` 未处理 `BinaryOperator::Elvis`，导致 `x ?: if (flag) (y ?: 5) else 0` 与 `x ?: ((y ?: 5) + 1)` 报 `UnsupportedNode`。
2. 修复：
   - `crates/lang-codegen/src/ssa/refine/elvis/fallback.rs`：在 `operand_ok` 中准入 `is_scalar_ty`、双侧 `expression_falls_through == Some(true)`、左侧满足 `position::nested_scalar_source` 且右侧递归满足 `operand_ok` 的嵌套 `BinaryOperator::Elvis`。`elvis.rs` 保持 998 行不变。
3. 回归测试（`crates/lang-cli/tests/native_cli/nullable_elvis_extended.rs`）：新增 `copyable_elvis_admits_nested_elvis_in_if_and_arith_fallbacks_on_both_entries`。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli nullable_elvis` | **55/55 通过**（20.50s），含新增 `copyable_elvis_admits_nested_elvis_in_if_and_arith_fallbacks_on_both_entries`。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（26.63s）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

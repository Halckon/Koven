# SPEC-1244：Copyable 标量 Elvis 回退准入纯标量调用表达式实参

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `scalar_binary_fallback` 对纯标量调用及其表达式实参的准入规则时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-n03-batch14@2f42bb8d0`（`feature/v1-n03-batch15`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 根因：`scalar_binary_fallback` 的 `Expression::Call` 分支仅允许 `scalar_call_arguments`（字面量/变量名读取），且根节点未涵盖纯标量 `Expression::Call`，导致 `x ?: (double(k + 1) + 1)` 与 `x ?: double(y ?: 4)` 报 `UnsupportedNode`。
2. 修复：
   - `crates/lang-codegen/src/ssa/refine/elvis/fallback.rs`：在 `scalar_binary_fallback` 的 `Expression::Call` 准入分支中新增位置无关标记、非跨线程、`Value | Borrow`、Copyable 标量且 `call_argument_completed` 的表达式实参递归检查（受 `depth` 上界保护）；同时在 `matches_root` 的标量分支中准入 `Expression::Call { .. }`。`elvis.rs` 保持 998 行不变，`fallback.rs` 为 804 行，`position.rs` 为 813 行。
3. 回归测试（`crates/lang-cli/tests/native_cli/nullable_elvis_extended.rs`）：新增 `copyable_elvis_admits_scalar_call_expr_args_on_both_entries`。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli nullable_elvis` | **56/56 通过**（22.09s），含新增 `copyable_elvis_admits_scalar_call_expr_args_on_both_entries`。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（26.79s）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

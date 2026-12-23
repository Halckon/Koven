# SPEC-1246：Copyable Elvis `if`/`when` 回退分支准入纯局部 `val` 块

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `scalar_binary_fallback` 的分支体准入规则时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-n03-batch14@2f42bb8d0`（`feature/v1-n03-batch15`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 根因：`scalar_binary_fallback` 内重复的 `branch_tail` 仅允许单条表达式语句，导致 `x ?: if (flag) { val t = k + 1; t * 2 } else { 0 }` 与 `when` 块内 `val` 回退报 `UnsupportedNode`。
2. 修复：
   - `crates/lang-codegen/src/ssa/refine/elvis/fallback.rs`：提取共用 `branch_ok` 辅助函数（`if` 与 `when` 共用），允许分支块中前导语句均为纯 Copyable `val` 声明且初始化表达式递归满足 `operand_ok`，尾部为满足 `operand_ok` 的表达式。`elvis.rs` 保持 998 行不变，`fallback.rs` 为 832 行。
3. 回归测试（`crates/lang-cli/tests/native_cli/nullable_elvis_extended.rs`）：新增 `copyable_elvis_admits_if_and_when_block_val_fallbacks_on_both_entries`。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli nullable_elvis` | **58/58 通过**（33.58s），含新增 `copyable_elvis_admits_if_and_when_block_val_fallbacks_on_both_entries`。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（33.00s）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

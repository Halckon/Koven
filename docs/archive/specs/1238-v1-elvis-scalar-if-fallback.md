# SPEC-1238：Copyable 标量 Elvis 右侧准入纯标量 `if` 表达式回退

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `scalar_binary_fallback` 对 Elvis 右侧纯标量 `if`/`else` 表达式的准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@221d33a01`（`feature/v1-n03-batch14`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 根因：`scalar_binary_fallback` 未准入带 `else` 分支的 `Expression::If`，导致 `x ?: if (flag) a else b` 与 `x ?: if (k > 0) k + 1 else -k` 报 `UnsupportedNode`。
2. 修复：
   - `crates/lang-codegen/src/ssa/refine/elvis/fallback.rs`：扩展 `scalar_binary_fallback`（根节点与递归 `operand_ok`）准入条件为简单布尔读取或 `boolean_fallback`、且两个分支均为单表达式并满足 `operand_ok` 的 `Expression::If`。`elvis.rs` 保持 1000 行不变。
3. 回归测试（`crates/lang-cli/tests/native_cli/nullable_elvis_extended.rs`）：新增 `copyable_scalar_elvis_admits_pure_if_fallback_on_both_entries`。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli nullable_elvis` | **50/50 通过**（18.97s），含新增 `copyable_scalar_elvis_admits_pure_if_fallback_on_both_entries`。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（26.15s）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

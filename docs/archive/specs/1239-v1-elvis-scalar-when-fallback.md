# SPEC-1239：Copyable 标量 Elvis 右侧准入纯标量 `when` 表达式回退

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `scalar_binary_fallback` 对 Elvis 右侧纯标量 `when` 表达式的准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@221d33a01`（`feature/v1-n03-batch14`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 根因：`scalar_binary_fallback` 未准入 `Expression::When`，导致 `x ?: when (k) { 0 -> 10; 1 -> 20; else -> 30 }`、无主语 `when` 以及嵌入算术中的 `when` 回退报 `UnsupportedNode`。
2. 修复：
   - `crates/lang-codegen/src/ssa/refine/elvis/fallback.rs`：扩展 `scalar_binary_fallback`（根节点与递归 `operand_ok`）准入纯 Copyable `Expression::When`（带主语时主语与 `WhenCondition::Expression` 须为同类型简单字面量或名称读取；无主语时条件须为布尔字面量、名称读取或 `boolean_fallback`；每个分支体须为单表达式并满足 `operand_ok`）。`elvis.rs` 保持 1000 行不变。
3. 回归测试（`crates/lang-cli/tests/native_cli/nullable_elvis_extended.rs`）：新增 `copyable_scalar_elvis_admits_pure_when_fallback_on_both_entries`。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli nullable_elvis` | **51/51 通过**（17.67s），含新增 `copyable_scalar_elvis_admits_pure_when_fallback_on_both_entries`。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（27.17s）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

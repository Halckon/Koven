# SPEC-1232：Copyable Elvis `if` 回退分支准入纯标量直接顶层调用临时值

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 Copyable Elvis 条件 `if` 回退分支中纯标量调用准入规则时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-n03-batch13@bee73883d` |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 在 `crates/lang-codegen/src/ssa/refine/elvis/fallback.rs` 的 `copyable_if_fallback` 的 `branch_ok` 中，准入去括号后的纯标量直接顶层调用临时值（复用 `super::copyable_call_temporary(inputs, root, inner, payload, false)`，禁止借用类根参数）。
2. 在 `crates/lang-cli/tests/native_cli/nullable_elvis_extended.rs` 新增 `copyable_elvis_scalar_call_in_if_fallback_runs_on_both_entries`（覆盖 `x ?: if (b) inc(a) else 0` 与缺值短路行为，单文件与项目双入口）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `cargo test -p lang-cli --test native_cli nullable_elvis` | **55/55 通过**（26.94s，含新增 `copyable_elvis_scalar_call_in_if_fallback_runs_on_both_entries`）。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（28.68s）；`elvis.rs` 989 行、`position.rs` 464 行、`fallback.rs` 541 行、`nullable_elvis_extended.rs` 596 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

# SPEC-1291：L20 链式 `MutableMap.remove` 嵌套 Elvis 汇合

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护嵌套/链式 `MutableMap.remove(k) ?: ...` Elvis 表达式准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@b51280838` |
| 代码提交 | `bbb053d61` |
| 所属 Phase | 3、4、5 |
| 路线图 | [L20](../../roadmap/by-stage.md)、[N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md)、[Guide 12](../../guide/12-collections-destructuring.md) |

## 范围

1. 在 `crates/lang-codegen/src/ssa/refine/elvis/position.rs` 的 `nested_scalar_source` 中将仅检查 `map_get` 的分支扩展为同时接受 `map_remove`（沿用命名接收者与纯 `read(receiver) && read(key)` 约束，不修改已达 996 行的 `elvis.rs`）。
2. 在 `crates/lang-cli/tests/native_cli/structural_map_keys.rs` 新增 `chained_map_remove_elvis_works_on_both_entries`，覆盖 `Int` 键与具名 `String` 键的链式与加括号嵌套 `remove ?: remove ?: fallback` 以及 `remove ?: get ?: fallback`（单文件与项目双入口）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `cargo test -p lang-cli --test native_cli structural_map_keys` | **18/18 通过**（8.07s，含新增 `chained_map_remove_elvis_works_on_both_entries`）。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（28.35s）；`elvis/position.rs` 944 行、`structural_map_keys.rs` 535 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

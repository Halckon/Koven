# SPEC-1218：Copyable Elvis 右侧支持纯标量二元运算回退

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 Copyable Elvis 右侧纯标量二元运算回退准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `main@981ded116`（`feature/v1-n03-batch13`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 在 `crates/lang-codegen/src/ssa/refine/elvis/position.rs` 新增 `pure_scalar_binary_fallback`：准入算术（`+`/`-`/`*`/`/`/`%`）与位运算（`shl`/`shr`/`ushr`/`and`/`xor`/`or`）的纯 Copyable 标量二元表达式，操作数仅限会 fall-through 的 Copyable 标量字面量、具名读取、带符号字面量或递归纯标量二元运算（深度上限 64）。
2. 在 `crates/lang-codegen/src/ssa/refine/elvis.rs` 的 `copyable_value_join` 中接入 `position::pure_scalar_binary_fallback`。
3. 在 `crates/lang-cli/tests/native_cli/nullable_elvis_extended.rs` 新增 `copyable_elvis_pure_scalar_binary_fallback_runs_on_both_entries`（覆盖 `a * 2 + 1`、常量 `1 + 2`、局部变量 `mask or 4`、`Double` 加法 `base + 1.5`，单文件与项目双入口）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `cargo test -p lang-cli --test native_cli nullable_elvis` | **41/41 通过**（23.68s，含新增 `copyable_elvis_pure_scalar_binary_fallback_runs_on_both_entries`）。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（1m 49s）；`elvis.rs` 990 行、`elvis/position.rs` 682 行、`nullable_elvis_extended.rs` 177 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

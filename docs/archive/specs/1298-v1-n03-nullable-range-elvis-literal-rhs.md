# SPEC-1298：可空 `IntRange?` / `LongRange?` Elvis 右侧支持区间字面量回退

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `IntRange?` / `LongRange?` Elvis 右侧直接使用 `..` / `..<` 表达式的准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@cb193bbb1` |
| 所属 Phase | 3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md)、[Guide 12](../../guide/12-collections-destructuring.md) |

## 目标与边界

补齐 [SPEC-1296](1296-v1-n03-nullable-range-elvis.md) 留下的区间字面量回退缺口：允许 `IntRange?` / `LongRange?` 的 Elvis 右侧直接使用纯 Copyable 端点的闭区间（`..`）与半开区间（`..<`）表达式。

- `crates/lang-codegen/src/ssa/refine/elvis/position.rs`：新增 `integer_range_literal_fallback()`，校验 `IntegerRangeOperationKind::Inclusive | Exclusive`、结果类型匹配 `payload`、两端 `falls_through == true` 且满足既有 `pure_copyable_read()`。
- `crates/lang-codegen/src/ssa/refine/elvis.rs`：在 `copyable_value_join()` 中接入 `integer_range_literal_fallback()`。
- `crates/lang-cli/tests/native_cli/nullable_range_elvis.rs`：新增 `nullable_range_elvis_literal_rhs`，覆盖 `r ?: (1..5)`、`r ?: (1..<5)`、`r ?: (a..b + 1)`、`rl ?: (10L..20L)`。

## 验收

- `IntRange?` / `LongRange?` Elvis 右侧使用闭区间、半开区间与纯 Copyable 端点表达式可在单文件与项目双入口编译运行。

## 本地实测

macOS arm64，LLVM 21.1.8。

| 验收项 | 目标与过滤器 | 实测结果 |
|---|---|---|
| 原生双入口回归 | `cargo test -p lang-cli --test native_cli -- nullable_range_elvis nullable_enum_move_elvis` | `3 passed; 0 failed`（`2.22s`） |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | `0 warnings`（`26.50s`） |

## 未运行项

- 全仓 `cargo test`、远端 Linux CI、ASan/LSan 以及受沙盒限制的 `/usr/bin/leaks` 检查未在本次环境中完成。

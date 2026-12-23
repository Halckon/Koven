# SPEC-1310：可空 IntRange? 与 LongRange? 局部与形参 Elvis 支持

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `IntRange?` / `LongRange?` 局部变量与形参 Elvis 准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@cb193bbb1` |
| 所属 Phase | 3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md)、[Guide 12](../../guide/12-collections-destructuring.md) |

## 目标与边界

修复 `crates/lang-codegen/src/ssa/refine/elvis.rs` 中 `inline_payload` 与 `lookup_payload_supported()` 的不对称：此前 `lookup_payload_supported()` 已包含 `BuiltinType::IntRange | BuiltinType::LongRange`，而 `inline_payload` 漏掉了这两种内建区间类型，导致局部 `IntRange?` / `LongRange?` 变量与形参的 Elvis 汇合被拒绝（报 `UnsupportedNode`）。

- `crates/lang-codegen/src/ssa/refine/elvis.rs`：在 `inline_payload` 中补入 `UnitTypeKind::Builtin(BuiltinType::IntRange | BuiltinType::LongRange)`。
- `crates/lang-cli/tests/native_cli/nullable_range_elvis.rs`（并在 `crates/lang-cli/tests/native_cli.rs` 注册）：新增 `nullable_range_elvis_local_and_parameter`，覆盖局部 `IntRange?`/`LongRange?`、`pickInt`/`pickLong` 表达式体形参及 `pickIntBlock` 块体 `return` 形参 Elvis。
- 边界说明：`IntRange?` / `LongRange?` Elvis 右侧直接使用区间字面量表达式（如 `r ?: (1..5)`）仍不在本片范围内（当前报 `UnsupportedNode`）。

## 验收

- 局部 `IntRange?` / `LongRange?` 变量与形参配合同类型区间变量回退可在单文件与项目双入口编译运行。
- 输出符合预期（`true true\ntrue true true true true\n`）。

## 本地实测

macOS arm64，LLVM 21.1.8。

| 验收项 | 目标与过滤器 | 实测结果 |
|---|---|---|
| 原生双入口回归 | `cargo test -p lang-cli --test native_cli nullable_range_elvis` | `1 passed; 0 failed`（`2.66s`） |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | `0 warnings`（`1m 45s`） |

## 未运行项

- 全仓 `cargo test`、远端 Linux CI、ASan/LSan 以及受沙盒限制的 `/usr/bin/leaks` 检查未在本次环境中完成。

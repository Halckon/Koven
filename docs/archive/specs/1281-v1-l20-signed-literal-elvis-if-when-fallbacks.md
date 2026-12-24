# SPEC-1281：L20 Elvis `if`/`when` 回退准入带符号字面量

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `getOrNull` / `checked*` / `*OrNull` 的 Elvis `if`/`when` 标量回退准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@b51280838` |
| 代码提交 | `55211b76a` |
| 所属 Phase | 2、4、5 |
| 路线图 | [L20](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md) |

## 范围

1. 在 `crates/lang-codegen/src/ssa/refine/elvis/fallback.rs` 的 `operand_ok`（`Expression::Prefix { Minus | Plus }`）中复用 `super::position::signed_literal(inputs, current)`，准入 `if`/`when` 回退分支中的带符号负/正字面量（如 `-1`、`-2`）。
2. 在 `fallback.rs` 的 `when` 候选条件检查（`cond_ok` 有 subject 分支）中同样复用 `super::position::signed_literal(inputs, root)`，准入负/正字面量匹配条件（如 `when (i) { -1 -> 99; else -> 0 }`）。
3. 在 `crates/lang-cli/tests/native_cli/checked_integer_composition.rs` 新增 `l20_fallbacks_support_signed_literals_in_if_and_when_on_both_entries`，覆盖 `List.getOrNull`、`Int.checkedDiv`、`Long.toIntOrNull` 接含负字面量的 `if`/`when` 回退（单文件与项目双入口）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `cargo test -p lang-cli --test native_cli checked_integer_composition` | **3/3 通过**（4.98s，含新增 `l20_fallbacks_support_signed_literals_in_if_and_when_on_both_entries`）。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（1m 25s）；`elvis/fallback.rs` 858 行、`checked_integer_composition.rs` 142 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

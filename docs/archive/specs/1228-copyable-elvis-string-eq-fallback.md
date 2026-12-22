# SPEC-1228：Copyable Elvis 二元运算回退准入纯 String 判等

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 Copyable Elvis 右侧 `String` `==` / `!=` 判等回退准入规则时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-n03-batch13@e188c02eb` |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 在 `crates/lang-codegen/src/ssa/refine/elvis/position.rs` 的 `pure_scalar_binary_fallback` 的判等分支中，扩展支持两侧均为 `BuiltinType::String` 的具名读取或纯文本字面量（不含插值）的 `==` / `!=` 比较。
2. 在 `crates/lang-cli/tests/native_cli/nullable_elvis_extended.rs` 新增 `copyable_elvis_string_eq_fallback_runs_on_both_entries`（覆盖 `x ?: (a == b)` 与 `x ?: (a != "no")`，单文件与项目双入口）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `cargo test -p lang-cli --test native_cli nullable_elvis` | **51/51 通过**（21.89s，含新增 `copyable_elvis_string_eq_fallback_runs_on_both_entries`）。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（25.25s）；`elvis.rs` 985 行、`elvis/position.rs` 906 行、`nullable_elvis_extended.rs` 501 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

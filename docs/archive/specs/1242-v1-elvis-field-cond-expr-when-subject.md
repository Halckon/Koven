# SPEC-1242：Copyable Elvis 回退中的 `if` 条件与 `when` 主语准入字段投影及纯算术

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `scalar_binary_fallback` 中 `if` 条件与 `when` 主语的准入规则时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-n03-batch14@2f42bb8d0`（`feature/v1-n03-batch15`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 根因：`scalar_binary_fallback` 中 `Expression::If` 条件未准入纯 Copyable 布尔字段投影，`Expression::When` 主语仅接受字面量或名称读取，导致 `x ?: if (b.flag) 10 else 20`、`x ?: when (k + 1) { ... }` 与 `x ?: when (b.k) { ... }` 报 `UnsupportedNode`。
2. 修复：
   - `crates/lang-codegen/src/ssa/refine/elvis/fallback.rs`：`if` 条件新增 `super::position::copyable_construction_fallback(inputs, root, cond_ty)`；`when` 主语改用 `operand_ok(inputs, root, ty, depth + 1)`。`elvis.rs` 保持 998 行不变。
3. 回归测试（`crates/lang-cli/tests/native_cli/nullable_elvis_extended.rs`）：新增 `copyable_elvis_admits_field_cond_and_expr_when_subject_on_both_entries`。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli nullable_elvis` | **54/54 通过**（20.57s），含新增 `copyable_elvis_admits_field_cond_and_expr_when_subject_on_both_entries`。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（1m 16s）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

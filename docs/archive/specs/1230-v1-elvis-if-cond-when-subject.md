# SPEC-1230：`if` 条件与 `when` subject 准入自有可空调用 Elvis

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 Elvis 在语句级 `if` 条件、`when` subject 及其等值/不等值比较中的位置准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@18935c3de`（`feature/v1-n03-batch12`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 根因：`elvis/position.rs` 的 `statement_value` 仅搜索 `if` 的分支体与无 subject `when` 的分支体，未搜索 `if` 的条件表达式或 `when` 的 subject 表达式，导致 `if ((renderOpt(1) ?: "none") == "1") { ... }`、`if (target == (renderOpt(2) ?: "none")) { ... }` 与 `when (renderOpt(2) ?: "none") { ... }` 报 `UnsupportedNode`。
2. 修复（`crates/lang-codegen/src/ssa/refine/elvis/position.rs`）：
   - 新增 `condition_value`，匹配去括号后的目标表达式，以及等值/不等值比较（`==` / `!=`）的左操作数，或左操作数为纯字面量/具名读取时的右操作数。
   - 在 `statement_value` 中为 `Expression::If { condition, .. }` 与 `Expression::When { subject: Some(subject), .. }` 接入 `condition_value`；保留 `subject.is_none()` 限制，确保带 subject 的 `when` 分支体仍不放开（与 `nested_owned_elvis_rejects_subject_when_value_if_and_lambda` 一致）。
3. 回归测试（`crates/lang-cli/tests/native_cli/nullable_elvis_extended.rs`）：新增 `owned_call_elvis_runs_in_if_condition_and_when_subject_on_both_entries`，覆盖 `if` 左/右操作数 `==`/`!=` 比较与 `when` subject 空/非空分支。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli nullable_elvis` | **43/43 通过**（31.37s），含新增 `owned_call_elvis_runs_in_if_condition_and_when_subject_on_both_entries` 与既有用例 `nested_owned_elvis_rejects_subject_when_value_if_and_lambda`。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（48.44s）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

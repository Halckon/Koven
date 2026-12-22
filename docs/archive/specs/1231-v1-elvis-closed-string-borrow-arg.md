# SPEC-1231：自有可空调用 Elvis 准入已闭合 `String` 字面量借用实参

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `owned_call_temporary_join` 对调用实参中已闭合纯 `String` 字面量 `Borrow` 临时值的准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@18935c3de`（`feature/v1-n03-batch12`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 根因：`owned_call_temporary_join` 仅通过 `scalar_call_arguments` 放行纯标量实参，导致 `greet("koven") ?: "anon"`（`fun greet(name: String): String?`）在单参 `String` 字面量 `Borrow` 临时值且贷款已于 `CallReturn` 闭合时仍报 `UnsupportedNode`。
2. 修复：
   - `crates/lang-codegen/src/ssa/refine/elvis/position.rs`：新增 `closed_string_call_arguments`，复刻 `scalar_call_arguments` 的标量准入（含可空标量形参），并额外放行无插值 `StringPart::Text(_)` 临时值在 `ParameterMode::Borrow` 且满足 `inputs.closed_shared_temporary_argument(at(source), expr)` 的实参（当前受限于该精确证明的 `call_loan_count == 1` 契约，覆盖单借用调用如 `greet("koven")`）。
   - `crates/lang-codegen/src/ssa/refine/elvis.rs`：`owned_call_temporary_join` 改用 `position::closed_string_call_arguments(inputs, source)`（`elvis.rs` 行数保持 988 行）。
3. 回归测试（`crates/lang-cli/tests/native_cli/nullable_elvis_extended.rs`）：新增 `owned_call_elvis_accepts_closed_string_literal_borrow_argument_on_both_entries`，覆盖 `val` 初始化、直接输出、字符串插值、`if` 条件与 `when` subject 组合。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli nullable_elvis` | **44/44 通过**（25.99s），含新增 `owned_call_elvis_accepts_closed_string_literal_borrow_argument_on_both_entries`。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（36.69s）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

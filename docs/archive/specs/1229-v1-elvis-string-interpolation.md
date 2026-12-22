# SPEC-1229：字符串插值内准入自有可空调用 Elvis

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护字符串插值（`UnitInterpolationPart::Format`）中的自有可空调用 Elvis 准入与外层临时值保存/恢复时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@18935c3de`（`feature/v1-n03-batch12`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 根因：
   - `elvis/position.rs` 的 `statement_value` / `call_argument` 以及 `elvis.rs` 的 `owned_call_temporary_join` 未识别 `UnitInterpolationPart::Format`，导致 `"v=${x?.toString() ?: "none"}"`、`"v=${renderOpt(1) ?: "none"}"`、`val msg = "v=${...}"` 与表达式体 `fun fmt(x: Int?): String = "v=${...}"` 报 `UnsupportedNode`。
   - 多段插值（如 `"${a}-${renderOpt(3) ?: "none"}-${renderOpt(null) ?: "empty"}-${b}"`）中，前一段 Elvis 产出的临时值仍登记在 `self.temporaries` 中等待外层表达式清理，第二段进入 `owned_call_temporary_elvis_join` 时触发 `!self.temporaries.is_empty()` 检查失败（`InvalidModel`）。
2. 修复：
   - `crates/lang-codegen/src/ssa/refine/elvis/position.rs`：新增 `interpolation_operand`，并在 `statement_value`（`val` 初始化与 `return`）和 `call_argument` 中递归允许插值 `Format` 操作数。
   - `crates/lang-codegen/src/ssa/refine/elvis.rs`：`owned_call_temporary_join` 的 `RefineBody::Expression` 分支同步接入 `position::interpolation_operand`。
   - `crates/lang-codegen/src/ssa/refine/build/expression/elvis.rs`：`owned_call_temporary_elvis_join` 入口以 `std::mem::take(&mut self.temporaries)` 保存外层未释放临时值，并在 `join` 后恢复。
3. 回归测试（`crates/lang-cli/tests/native_cli/nullable_elvis_extended.rs`）：新增 `owned_call_elvis_runs_inside_string_interpolation_on_both_entries`，覆盖安全调用 `toString()`、普通可空调用、局部变量初始化、表达式体函数以及多段双 Elvis 插值。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归（Elvis） | `cargo test -p lang-cli --test native_cli nullable_elvis` | **42/42 通过**（25.36s），含新增 `owned_call_elvis_runs_inside_string_interpolation_on_both_entries`。 |
| 原生 CLI 回归（插值） | `cargo test -p lang-cli --test native_cli display_interpolation::` | **7/7 通过**（9.53s）。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（39.66s）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

# SPEC-1227：可空安全调用实参含嵌套 `NullBranch` 时的外层绑定对称析构

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护可空安全方法调用（`a?.method(args...)`）中短路实参引用外层 `MoveOnly` 具名绑定时的分支析构平衡时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@18935c3de`（`feature/v1-n03-batch12`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 根因：`a?.add(b?.n ?: 0)` / `a?.add(b?.get() ?: 0)` 在 `a` 为可空 `MoveOnly` 类时，`present` 分支内短路求值实参触发了外层 `MoveOnly` 具名绑定 `b` 的最后一次使用析构（如 `AfterExpression(b)`），而 `absent` 分支跳过了实参求值且未补齐 `b` 的析构，导致 `verify_program` 在 `Block(0)` 的 `when_null` 边报 `MissingOwnedExit`。
2. 修复（`crates/lang-codegen/src/ssa/refine/build/safe_call.rs`）：
   - 进入 `present` 前快照 `dead_before_present = self.dead.clone()`。
   - 若 `present` 正常汇合（`present_outcome.is_some()`），收集本分支新增进入 `dead` 且在 `self.bindings` 中的 `MoveOnly` 具名绑定 `newly_dead_in_present`，并在 `absent` 分支调用 `self.end_views_of(symbol, span)?` 与 `ROp::Drop { owner: slot }` 补齐对称析构；若 `present` 发散，则将 `self.dead` 恢复为 `dead_before_present` 供存活的 `absent` 路径继续。
3. 回归测试（`crates/lang-cli/tests/native_cli/safe_member.rs`）：新增 `safe_call_nested_null_branch_arguments_drop_symmetrically_in_both_entries`，覆盖 `a?.add(b?.n ?: 0)`（全部 4 种空/非空组合）、`a?.add(b?.get() ?: 0)`、`b` 在调用后仍被使用（不被提前析构），以及精确 `deinit` 顺序验证。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli safe_member::` | **27/27 通过**（14.86s），含新增 `safe_call_nested_null_branch_arguments_drop_symmetrically_in_both_entries`。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（37.70s）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

# SPEC-1267：`inout` 接收者与前缀 `String` 借用实参配合后缀 `?` 传播

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `receiver_call_prefix_ends` 与 `SingleReceiverFacts::propagation_end` 对独占接收者借用配合 `?` 传播的准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@5b983eb29`（`feature/v1-n08-batch16`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [N08](../../roadmap/by-stage.md) |
| 规范 | [Guide 10](../../guide/10-ownership-borrowing-drop.md) |

## 范围

1. 根因：在 `inout` 接收者方法调用的参数列表中，如果前缀存在 `String` 借用实参且后续实参触发 `Result` 后缀 `?` 传播，`receiver_call_prefix_ends()` 仅允许共享接收者，`SingleReceiverFacts::propagation_end()` 也仅接受 `SharedLoan` 对应的 `receiver_return_ends()`，导致早退路径的前缀借用结束事实缺失或无法匹配。
2. 修复：
   - `crates/lang-frontend/src/ownership_checking/compilation_unit/dataflow/drop_planner/receiver_loan_end.rs`：在 `propagation` 为真时允许 `self.observes_exclusive_root_return(receiver)` 进入 `receiver_call_prefix_ends()`。
   - `crates/lang-codegen/src/ssa/refine/single_receiver_facts.rs`：`propagation_end()` 额外接受 `UnitReceiverOwnershipKind::ExclusiveLoan` 且满足 `is_receiver_reservation() && activation_point() == Some(call)` 的接收者事实，不改动 `action_source.rs` 中仅面向共享借用的 `receiver_return_ends()` 投影。
3. 回归测试（`crates/lang-cli/tests/native_cli/propagation_operands.rs`）：新增 `inout_receiver_method_with_prefix_string_and_result_propagation_on_both_entries`，覆盖双入口。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli propagation_operands` | **13/13 通过**（26.41s），含新增 `inout_receiver_method_with_prefix_string_and_result_propagation_on_both_entries`。 |
| 前端 Result 回归 | `cargo test -p lang-frontend --test builtin_result` | **17/17 通过**（0.09s）。 |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（2m 57s）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

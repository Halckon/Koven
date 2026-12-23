# SPEC-1269：N08 `inout` 可变接收者方法前序借用临时 `String` 后的 `Result` 传播

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `inout` 方法调用的接收者预留借用及 `?` 提前返回清理时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@b51280838` |
| 代码提交 | `191b2fba2` |
| 所属 Phase | 3、4、5 |
| 路线图 | [N08](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md) |

## 范围

1. 在 `crates/lang-frontend/src/ownership_checking/compilation_unit/dataflow/drop_planner/receiver_loan_end.rs` 的 `propagating_class_method` 中，除既有 `SharedLoan` + `ParameterMode::Borrow` 外，准入满足 `observes_exclusive_root_return` 的 `ExclusiveLoan` + `ParameterMode::Inout` 普通类接收者根。
2. 在 `crates/lang-codegen/src/ssa/refine/single_receiver_facts.rs` 的 `propagation_end` 中，保留 `SharedLoan` 对 `unique_call_return_end` 的既有核对；对 `ExclusiveLoan`（历史 `receiver_call_return_ends` 投影有意仅含 `SharedLoan`），核对 `is_receiver_reservation()` 与 `activation_point() == Some(call)`。
3. 在 `crates/lang-cli/tests/native_cli/propagation_operands.rs` 新增 `inout_method_propagation_ends_borrowed_string_args_before_drop`，覆盖单/双前序共享临时 `String` 实参、连续传播 `log.record(label(ok)?, step(x)?)` 以及成功/失败路径上的 `deinit` 顺序（单文件与项目双入口）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `cargo test -p lang-cli --test native_cli propagation_operands` | **13/13 通过**（18.73s，含新增 `inout_method_propagation_ends_borrowed_string_args_before_drop`）。 |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（52.24s）；`receiver_loan_end.rs` 694 行、`single_receiver_facts.rs` 483 行、`propagation_operands.rs` 529 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

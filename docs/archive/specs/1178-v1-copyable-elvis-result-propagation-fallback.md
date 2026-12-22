# SPEC-1178：Copyable Elvis 右侧支持纯标量实参的 `Result` `?` 错误传播回退

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 Copyable Elvis 右侧 `f(...)?` 错误传播回退与短路求值时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-1145-batch@068e88822`（接续 SPEC-1150） |
| 所属 Phase | 4、5 |
| 路线图 | [N08](../../roadmap/by-stage.md)、[N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md) |

## 范围

1. 在 `ssa/refine/elvis/position.rs` 新增 `result_propagation_fallback`，在 `ssa/refine/elvis.rs` 的 `copyable_value_join` 中接纳 `borrow_return`/`carrier_return` 为空、返回载体匹配且操作数为无接收者纯标量实参调用/变量/字面量的 `result_propagation` 回退表达式。
2. 保持 `elvis.rs` 为 992 行、`position.rs` 为 599 行（均 ≤ 1000 行）。
3. 在 `result_payload_composition.rs` 中补充局部可空槽位 `val opt: Int? = a; val x = opt ?: fetch(flag)?` 的双入口回归测试，覆盖非空短路、`null` + `Ok` 与 `null` + `Err` 错误传播。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `native_cli` 的 [result_payload_composition](../../../crates/lang-cli/tests/native_cli/result_payload_composition.rs) | 7 项全部通过（含新增 `copyable_elvis_right_propagates_result_and_short_circuits_when_present`）。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | 0 警告通过（37.59s）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或 Linux ASan/LSan 门禁。

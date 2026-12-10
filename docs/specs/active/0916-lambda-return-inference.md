# SPEC-0916：无参 lambda 的 return 参与定型与推导

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护无 expected 的无参 lambda 定型、lambda 内 `return` 或泛型推导中的 lambda 实参 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2–4 |
| 启用账本 | [v0.72](../../archive/migrations/v0.72-enablement.md) |
| 语言规范 | [Guide 03 lambda 定型](../../guide/03-types-generics.md)、[Guide 07 泛型推导](../../guide/07-calls-lambdas-closures.md#泛型-callable-实例化与-overload-lambda-隔离) |
| 路线图 | T1、N04 |
| 前置 Spec | [SPEC-0914](0914-lambda-tail-inference.md)、[SPEC-0915](0915-thread-frontend.md) |

## 问题

V1 程序 `worker_pipeline` 写 `thread(move { s1.send("a"); return 2 })`。按 v0.71，只有尾值参与推导，
该调用报 L0140。根因更深：无 expected 的无参 lambda 以一个 deferred 类型作为 `return` 的对照，该类型从不
与尾值汇合，于是 `{ return 5 }` 定型为 `() -> Nothing` 而运行时返回 5（`run` 报 lowering `MissingFact`），
`if (c) { return "x" }; 2` 这类混型也被 `check` 接受。

## 设计（2026-12-10 用户裁定：方案 2，扩展 Guide）

- 无 expected 的无参 lambda 推导 `() -> R`：body 内退出该 lambda 的每个 `return value`（无 expected 检查，
  裸 `return` 为 `Unit`）与 body 结果（jump 结尾时为 `Nothing`）按源码顺序作 Guide 06 的分支封闭 join
  （复用 `join_control_types`），无公共类型报 L0089。
- 收集器只属于当前 callable body：`check_lambda_body` 以显式 `collect_returns` 开启，进入任何 lambda body
  时保存并清空外层收集器、结束时恢复，因此嵌套 lambda 的 return 不影响外层。有 expected 的 lambda、具名函数
  不收集（其 return 照旧对照已知返回类型）。
- 泛型推导（SPEC-0914）读取同一 R，无需改动推导路径；推出 `() -> Nothing` 仍为 L0140。
- 实现集中在 `bodies/checker/lambda_return.rs`；`checker.rs` 只增加收集器字段接线。

## 非目标与已知限制

- 无 expected 的 lambda 中 `return null` 与独立 `null` 一样无法推导，仍为 L0083；写出 Function 类型即可。
  if 分支尾值对 `null` 的专门处理不扩展到 return 值。
- 整数字面量的跨结果 widening（如 `return 1` 与尾值 `2L`）不做，按既有 join 拒绝。
- 既有后端缺口（与本片无关，check 通过、native lowering `UnsupportedNode`）：lambda 内嵌套 lambda；
  返回 nullable 的 lambda。相关用例只验证 `check`。
- 历史单文件检查器（`#[cfg(test)]` oracle）不改。

## 验收

- `native_cli lambda_return_inference` 6 项：双入口运行 `{ return 5 }`、早退 return 与尾值汇合、裸 return；
  嵌套 lambda 的 return 不进入外层、有 expected 的 `return null` 通过 check；混型 return/尾值与 return/return
  只报 L0089；泛型 `make({ return 8 })` 与早退写法双入口运行，只 abort 的 lambda 只报 L0140；
  `thread(move { ...; return 2 })` 与裸 return 推出 `Thread<Int>`/`Thread<Unit>`；无 expected 的 `return null` 报 L0083。
- `multifile_type_checking generics`：原 `fromFactory({ return 1 })` 现可推导，L0140 覆盖改用带参 lambda
  `fromFactory({ x -> 1 })`。
- `native_cli lambda_tail_inference`（SPEC-0914）：原 jump 结尾用例 `run { return 2 }` 现推出 `Int`，改为只 abort 的
  `run { error("stop") }` 保持 L0140 覆盖。

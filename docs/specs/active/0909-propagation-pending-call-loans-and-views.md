# SPEC-0909：`?` 失败边结束待定调用借用与活动视图

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护 Result `?` 的 refine 降级 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4 |
| 语言规范 | [Guide 09 错误与 `?`](../../guide/09-nullability-errors.md) |
| 路线图 | N08、V1 |
| 前置 Spec | [SPEC-0908](0908-rc-payload-string-operand.md) |

V1 验收程序 `expr_eval` 因两处 `?` 降级失败（`UnsupportedNode`）：同一实参表中的第二个 `?`
（`combine(e.op, eval(e.left.value)?, eval(e.right.value)?)`），以及借用 enum 的 `is` 臂内的 `?`。
语义已由 Guide 规定，本切片只补实现，不改 Guide。

## 根因

Refine 的 `result_propagation` 在存在外层调用的待定实参借用（`pending_call_loans`）或活动视图
（`active_views`）时一律拒绝。失败边经 `finish_return_drops` 结束这两类状态（与 `return` 相同），
但该函数会消费 builder 状态，而成功边需要继续持有它们。

## 实现

- 失败边进入前快照 `active_views` 与 `pending_call_loans`，失败边 `owner_return` 之后恢复，再进入成功边；
  与 if/when 分支恢复外层视图的既有做法一致。失败边仍先结束调用借用、再结束视图、再按前端
  `ControlTransfer` drop 事实析构。
- 其余守卫（序列/Map 循环、临时 owner、插值 owner、结果源借用）不变。

## 非目标

Borrow 参数 `b: Box<T>` 的 `b.value` 作为 `?` 调用实参（走另一条 Box 实参准入路径）；循环内序列/Map 迭代中的 `?`；
待定 MoveOnly 临时实参跨 `?` 失败边。

## 验收

- Phase 4：`native_cli propagation_operands` 2 项，单文件与 project 双入口。两项分别是：同一实参表两个 `?`，
  第一或第二个失败时已借出的 owner 恰好析构一次；借用 enum 臂内对 Box 字段投影的递归 `?`，失败边不提前析构。
  撤下修复时两项均失败。
- conformance：`expr_eval` 两入口输出与 `expected.txt` 逐字节一致（含除零与解析错误路径），晋升为 `run_ok`。

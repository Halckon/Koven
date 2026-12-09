# SPEC-0912：lambda 与 callable view 的 inout 参数

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护闭包 thunk 布局或 callable view 签名 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4 |
| 语言规范 | [Guide 03 函数类型](../../guide/03-types-generics.md)、[Guide 07 lambda 参数契约](../../guide/07-calls-lambdas-closures.md) |
| 路线图 | N04 |
| 前置 Spec | 无 |

Guide 与前端已允许 `(inout T) -> R`：lambda 参数按期望函数类型获得 Inout 契约，调用点以 `&place` 交付。
后端此前在两处显式拒绝：闭包 thunk 布局（`closure/layout.rs`）与 Borrow 函数参数的 callable view 签名
（`call_lifetimes::view_type`）。`buildString`（StringBuilder，SPEC-0913）依赖此能力。

## 实现

- thunk 参数与 callable view 参数的 `Inout` 映射为 `EntityType::Loan { kind: Exclusive }`，与普通函数 inout 参数一致；
  thunk 签名仍为 [ADR-0009](../../adr/accepted/0009-concrete-closure-internal-abi.md) 的“环境、用户参数 → 返回值”。
- 布局准入：Inout 参数与 Borrow 参数同样接受可存储类型（含 MoveOnly 类）。
- 删除 `unsupported_closure_surfaces_remain_atomic_boundaries` 中已不再是边界的 inout 参数条目。

## 非目标

普通函数同样不支持的形态（如对 `inout String` 参数整体重新赋值）；inout 参数的 lambda 逃逸或存入字段/容器。

## 验收

- `native_cli inout_lambda_parameters` 2 项，单文件与 project 双入口：带捕获的整数 inout lambda 两次写回；
  体内转交 inout 函数；局部函数值 `(inout Int) -> Unit` 调用；类 inout 参数调用 inout 方法；
  体内整体替换类值时旧值立即析构、新值由调用方持有至作用域结束。修复前两项均以 UnsupportedNode 失败。

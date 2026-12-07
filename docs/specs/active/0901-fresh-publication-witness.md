# SPEC-0901：更新 fresh publication 回滚测试的不支持见证

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护 `fresh_publication_tests` 的回滚见证 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | SSA / 测试维护 |
| 路线图 | — |

## 背景

`ordinary_fresh_unit_later_lowering_failure_rolls_back_then_recovers` 需要一个前端合法、codegen 以 `UnsupportedNode`
拒绝且错误位于 `later` 函数之后的见证，用以观察已记录候选的回滚。原见证 `consume("${1.0}")` 在刷新分支接通 Double
插值后可以正常 lowering，测试因此在 #693 的 CI 中失败。

## 范围

- 见证改为泛型 `Equatable` 函数以 `Double` 实例化：`same(1.0, 2.0)`。其参数 `left` 在泛型实例中以借用读取，
  当前 lowering 报 `UnsupportedNode`（与 SPEC-0900 记录的缺口相同）。
- 断言的拒绝切片由 `"${1.0}"` 改为 `left`；其余发布/回滚断言不变。

## 非目标

修复该 lowering 缺口；修改发布或回滚逻辑。

## 验收

- `cargo test -p lang-codegen --lib --features loan-observation-test-support fresh_publication_tests` 2 项通过。
- 该缺口被修复时本测试会再次失效，届时须换用新的不支持见证。

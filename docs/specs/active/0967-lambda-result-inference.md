# SPEC-0967：lambda 结果参与泛型推导（S2）

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护泛型 callable 推导、lambda 实参检查顺序或 L0140 时 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2（类型检查）；4/5 复用既有泛型实例与 lambda lowering |
| 语言规范 | [Guide 07 范围与边界：lambda 结果补解](../../guide/07-calls-lambdas-closures.md#范围与边界)（v0.85，[启用账本](../../archive/migrations/v0.85-enablement.md)） |
| 路线图 | S2（map/fold 的前置；[提案 §3.2](../../proposals/v1-undefined-surfaces.md#32-lambda-返回值参与泛型推导s2)） |
| 前置 | [SPEC-0914](0914-lambda-tail-inference.md)（v0.70 无参 lambda 尾值推导）、[SPEC-0916](../../archive/specs/0916-lambda-return-inference.md)（v0.72 lambda return 收集） |

## 背景

`fun <T, R> mp(xs: List<T>, f: (T) -> R): List<R>` 调用 `mp(xs) { it * 2 }` 现报 L0140：`R` 只能由 lambda 结果得到，
而现行规则只读取非 lambda 实参（v0.70 例外仅限无参 lambda）。

## 用户决定（2026-12-14）

Q-B1–B3 是：非 lambda 信息过滤后恰剩一个候选时，按源码顺序逐个 lambda 补解，后项可用前项的解；不回溯；
不从 body 或显式参数标注猜参数类型；`Nothing` 结果不提供解；不从 expected 结果类型反推。

## 验收（先写失败测试）

| 项 | 证据 | 结果 |
|---|---|---|
| `mp(xs) { it * 2 }` 推出 `R = Int`；带参 lambda 用 `return value` 时按 join 定型 | frontend 定向测试 | 待验 |
| `fold(xs, 0L) { acc, x -> acc + x }`：R 由初值确定，lambda 按普通 expected 检查（行为不变） | frontend | 待验 |
| 两个 lambda：后一个的参数类型依赖前一个补出的解 | frontend | 待验 |
| 参数类型含未解变量 → L0140；补解与已有解冲突 → L0140；结果为 `Nothing` → L0140 | frontend 负例 | 待验 |
| 多候选时 lambda body 不参与选择（既有 L0123/L0124 行为不变） | 既有 overload trial 测试 | 待验 |
| `val ys: List<Long> = mp(xs) { it }` 不反推（报类型不匹配） | frontend 负例 | 待验 |
| 推导结果在 native 上运行（用户泛型函数调用 lambda 并返回 `List<R>`） | native_cli | 待验 |

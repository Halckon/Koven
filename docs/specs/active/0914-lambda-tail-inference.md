# SPEC-0914：无参 lambda 尾值参与泛型推导

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护泛型调用推导或 lambda 实参定型 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2 |
| 语言规范 | [Guide 07 泛型推导](../../guide/07-calls-lambdas-closures.md#泛型-callable-实例化与-overload-lambda-隔离) |
| 启用账本 | [v0.70](../../archive/migrations/v0.70-enablement.md) |
| 路线图 | T1、N04 |
| 前置 Spec | 无 |

T1 的 `thread(move { ... })` 需要从 body 尾值推出 `T`；现行规则只读取非 lambda 实参，因此报 L0140。

## 实现

- `select_mapped_call`：调用只有一个候选且需要推导时，`tail_inferred_lambda_arguments` 选出映射到零参数
  Function 形参、其返回类型含候选类型参数的无参 lambda；`check_generic_inference_arguments` 对这些下标不推迟，
  按无 expected 的独立 lambda 定型（Guide 03），类型进入推导输入。多候选路径不变。
- 推出 `() -> Nothing`（jump 结尾）时 `jump_tail_lambda_parameter` 以 L0140 拒绝，避免推出 `T = Nothing`。

## 非目标

结果 expected type 参与推导；带参 lambda 推导；lambda body 选择 overload。泛型函数内调用 `own` 的
`move () -> T` 形参在后端仍为 UnsupportedNode（与推导无关的既有缺口，显式类型实参同样复现），留给 T1 后端切片。

## 验收

- `native_cli lambda_tail_inference` 3 项：双入口运行普通无参 lambda 推出 Int/String/Unit 及与其他实参共同推导；
  `move` literal 推导并满足 Transferable 上界、`Rc` 尾值报 L0141；带参 lambda L0140、jump 结尾 L0140、overload L0123。
- `multifile_type_checking generics`：原 `fromFactory({ 1 })` 现可推导，改为 `{ return 1 }` 保持 L0140 覆盖。

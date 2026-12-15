# SPEC-0967：lambda 结果参与泛型推导（S2）

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护泛型 callable 推导、lambda 实参检查顺序或 L0140 时 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2（类型检查）；4/5 复用既有泛型实例与 lambda lowering |
| 语言规范 | [Guide 07 范围与边界：lambda 结果补解](../../guide/07-calls-lambdas-closures.md#范围与边界)（v0.86，[启用账本](../../archive/migrations/v0.86-enablement.md)） |
| 路线图 | S2（map/fold 的前置；[提案 §3.2](../../proposals/v1-undefined-surfaces.md#32-lambda-返回值参与泛型推导s2)） |
| 前置 | [SPEC-0914](0914-lambda-tail-inference.md)（v0.70 无参 lambda 尾值推导）、[SPEC-0916](../../archive/specs/0916-lambda-return-inference.md)（v0.72 lambda return 收集） |

## 背景

`fun <T, R> mp(xs: List<T>, f: (T) -> R): List<R>` 调用 `mp(xs) { it * 2 }` 现报 L0140：`R` 只能由 lambda 结果得到，
而现行规则只读取非 lambda 实参（v0.70 例外仅限无参 lambda）。

## 用户决定（2026-12-14）

Q-B1–B3 是：非 lambda 信息过滤后恰剩一个候选时，按源码顺序逐个 lambda 补解，后项可用前项的解；不回溯；
不从 body 或显式参数标注猜参数类型；`Nothing` 结果不提供解；不从 expected 结果类型反推。

## 设计

1. **第二段推导**（`type_checking/compilation_unit/bodies/checker/calls/lambda_result.rs`）：沿用既有预检
   （receiver 与非 lambda 实参先定型、lambda 推迟并保存原位置 flow），再按源码顺序处理每个推迟的 lambda：
   由 receiver 与已定型实参（含前面 lambda 补出的类型）求部分解；对应 Function 形参的参数类型代入后
   完全确定、而返回类型仍含未解类型参数时，在 lambda 原位置的 flow 下检查它，得到 `(P…) -> R` 并作为
   已定型实参交给既有实例化；参数类型仍含未解变量或返回类型已定的 lambda 保持原推迟路径（前者由实例化
   报 L0140，后者按普通 expected 检查）。部分解冲突时停止补解，冲突仍由实例化报告。不回溯。
2. **lambda 定型**（`checker/lambda.rs`）：补解中的 lambda 不经外层 expected 比较；`LambdaResultState.target`
   把参数已定的 Function 交给该 lambda，参数按其定型，结果沿用 v0.72 无 expected 的 join（尾值与 body 内
   `return value`，`collect_returns`）。结果为 `Nothing` 时由既有 `jump_tail_lambda_parameter` 报 L0140。
3. **唯一候选判定**（`checker/calls/overload.rs`、`generic.rs`）：映射后只剩一个候选时直接补解；多个映射候选
   在适用性试探期间（`LambdaResultState.probing`）把“只出现在某个推迟 lambda 对应 Function 形参结果位置”的
   未解类型参数视为待定、不淘汰候选（`lambda_result_pending`），按非 lambda 实参过滤后恰剩一个时先补解再完成
   实例化；仍剩多个时沿用隔离 trial，lambda body 不参与选择。
4. v0.70 无参 lambda 的既有路径（`tail_inferred_lambda_arguments`）不变；语法形状（参数个数、`move`）与形参不
   相容的 lambda 不参与补解，留给既有诊断。

## 验收（先写失败测试）

| 项 | 证据 | 结果 |
|---|---|---|
| `mp(xs) { it * 2 }`、尾 lambda、`return value` 与尾值 join、映射后唯一与非 lambda 实参过滤后唯一的 overload | `lang-frontend` `multifile_type_checking::lambda_result_inference::lambda_results_complete_the_unique_candidate_instance` | 实现前 6 处 L0140/L0123（红），实现后通过 |
| `fold(xs, 0, { acc, x -> acc + x })`：R 由初值确定，lambda 按普通 expected 检查 | 同上 | 实现前后均通过（行为不变） |
| 两个 lambda：后一个参数类型依赖前一个补出的解（`chain`） | 同上 | 通过 |
| 参数类型含未解变量 → L0140；后项返回类型已由前项确定时按普通 expected 报 L0084；结果为 `Nothing` → L0140 | `lambda_results_do_not_guess_parameters_or_select_overloads` | 通过 |
| 同参数形状的多候选：lambda body 不参与选择（L0123/L0124） | 同上；`native_cli::lambda_tail_inference::inference_stays_local_for_parameterized_jump_and_overloaded_lambdas` | 通过 |
| `val ys: Box<Long> = mp(xs) { it }` 不反推，报 L0084 | 同上 | 通过 |
| native：`via(21) { it * 2 }`、`chain` 两段、`return` 与尾值 join 的单态实例运行 | `native_cli::lambda_result_inference::parameterized_lambda_results_infer_type_arguments_natively`（单文件 + 项目） | 实现前 L0140（红），实现后 macOS arm64 通过 |
| 回归（macOS arm64） | `cargo fmt --check`；`cargo clippy -p lang-frontend -p lang-cli --all-targets -- -D warnings`；`lang-frontend` 全量；`native_cli lambda_` 13 项（`--test-threads=2`）；`check_rust_sizes.py --base origin/main`；`check_docs.py` | 均通过；`lang-frontend` 全量 4557 项 0 失败。`lang-cli` 全量、`lang-codegen` 与 conformance 未跑，依赖 CI |

v0.70 的旧 native 负例中，`apply { n -> n }`（带参 lambda）与“按实参个数映射后唯一的 `pick { 1 }`”在 v0.86 下合法，已从负例移除，
重载负例改为两个同为单参数 Function 形参的候选。

## 剩余不确定性

- 只交付 Phase 2 推导；native 只验证了顶层泛型函数（`via`/`chain`）的单态实例。成员泛型（owner 特化后补解）与
  可信扩展 receiver（SPEC-0966）上的 `map`/`fold` 尚无端到端用例，需在发布这些库成员时补。
- `lambda_result_pending` 只按结果位置判定是否待定；同一类型参数同时出现在其他 lambda 参数位置的多候选组合未逐一
  构造用例。

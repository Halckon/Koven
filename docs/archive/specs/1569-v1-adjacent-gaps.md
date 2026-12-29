# SPEC-1569：遍历写入、嵌套闭包与候选借用的相邻缺口

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对遍历中写兄弟元素、读取元素内的 Map、嵌套闭包与 `inout` 捕获、`when` 的字段与 `inout` 候选，或函数结果中移交的 Elvis 回退值如何原生生成时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | [SPEC-1565](1565-v1-generic-value-results.md)、[SPEC-1566](1566-v1-borrow-aliases-and-payload-loans.md)、[SPEC-1567](1567-v1-closure-forwarding-and-capture.md)、[SPEC-1568](1568-v1-remaining-sources.md) |
| 所属 Phase | 3–4 |
| 路线图 | [N04、N08](../../roadmap/by-stage.md) |
| 规范 | [Guide 07](../../guide/07-calls-lambdas-closures.md)、[Guide 09](../../guide/09-nullability-errors.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md)、[Guide 12](../../guide/12-collections-destructuring.md)；不改语言语义 |

前几片留下的写法：`kovenc check` 通过而 `kovenc build` 失败，或以 `deferred codegen facts` 拒绝。

## 范围

| 写法 | 原因 | 现在 |
|---|---|---|
| `for (x in k.g[0]) { k.g[1].add(x) }` | 遍历期间整个字段只有共享借用 | 直接写、整体替换、`this`、`inout`、多层字段都支持；循环体可读写 `k` 的其他字段 |
| `println("${ms[0].requireValue("a")}")`、`ms[0].withValue(…)` | Map 接收者只认局部与字段 | 接收者可为元素或元素的字段，下标与键可带 `?` |
| `val g = { val h = { f() + 1 }; h() }` | 嵌套 lambda 只认几种固定形状；thunk 内不能再捕获函数值 | 任意层数，可再捕获外层已捕获的函数值，也可把它作实参传递 |
| `val f = move { k.n }`，之后不调用 | 未被选中的 lambda 不登记资源析构 | 环境与体内资源各析构一次 |
| `val f = { e.item.n }`，`e` 为 `inout` 形参或 `inout fun` 的 `this` | 只读捕获排除 `inout` | 以共享借用再借出；闭包结束后可再写入。已判型的枚举与普通值同样 |
| `when (p.text) { l.text -> … }`；`inout s: String` 作候选或主体 | 候选只认名称与临时文本 | 只在比较期间借用；`mk().text` 作候选时父对象在比较完成时析构 |
| `show(mk().n)`，形参为 `String?` | 临时父对象的字段只认同类型形参 | 以同布局的可空视图借出，父对象保留到调用返回 |
| `fun <T> pick(own a: T?, own b: T): T = keep(a) ?: b` 以 MoveOnly 实例化 | 未选中的 `b` 没有析构点 | 支持，见下 |

顺带修好两处基点上的内部错误：`inout fun` 内省略 `this` 的 `for (x in g)` 改写其他字段（原 `InvalidModel`），以及省略 `this` 的
`xs[i]` 直接传参（原 `MissingFact`）。

## 决定

- **兄弟元素**：容器字段改持独占借用，被遍历元素与被写元素各自再借出。两个不同的常量下标由验证器证明不相交；
  读写其他字段改用字段级借用。证明不了的写法仍然拒绝。
- **嵌套闭包**：每层 lambda 有自己的 thunk，环境只取自紧邻的外层，与 Guide 07 一致；外层环境中的函数值视图逐层再借出（ADR-0034）。
  取代原先按形状识别的两种嵌套与三层专用准入。
- **资源登记**：thunk 随闭包构造一起生成，因此所有检查过的 lambda 都登记体内资源的析构，不再先判断是否会被调用。
- **函数结果中的回退值**：Guide 10 规定资源在作用域末尾按声明逆序析构。`= a ?: b` 与 `return a ?: b` 求值后立即进入函数出口，
  所以 `b` 是最后声明的存活值时，在非空分支出口析构与在函数出口析构次序相同，由前端登记。其余位置需要运行时析构标志，不在本片。

SSA 验证器与所有权影子内核都没有放宽，Guide 没有改动。

## 仍不支持

- **绑定到局部的 mutating closure**：`val f = { c += 1 }; f()` 与 `val g = { f() }`。Guide 07 允许，但环境需要独占捕获槽，
  其表示由仍待接受的 [ADR-0036](../../adr/proposed/0036-exclusive-closure-capture-storage.md) 决定，本片不代为决定。直接写在实参位置可用。
- 修改外部变量的 lambda 直接写在实参位置时，其中再写 lambda：`ap({ val h = { n + 1 }; c += h() })`（原有缺口，同属上条的环境问题）；
- 写兄弟元素的循环体内整体使用根对象 `show(k)`、`&k.g[1]` 传给 `inout` 形参、调用根对象的隐式 `this` 方法、闭包捕获根对象，
  或根对象来自判空后的可空变量、又使用外层对象的其他字段；
- `for (x in ps[0].xs) { ps[1].n += x }` 在 `check` 阶段报内部错误 `invalid compilation-unit argument place`（原有缺口）；
- 函数值形参直接作 `withValue` 的回调：`m.withValue("a", f)`（原有缺口）；
- 枚举成员函数内 `if (this is E.A) { val f = { item.n } }`：闭包经隐式 `this` 读取载荷（原有缺口）；
- 非空主体配可空候选：`when (s) { l.opt -> … }`，以及 `inout` 的 `String?` 作主体；
- 闭包捕获 `own` 接收者的 `this`（原有缺口）；
- `inout` 的可空标量作 Elvis 左侧：`o ?: 7`，`o` 为 `inout Int?`（原有缺口）；
- 带 `deinit` 的值只在一条路径上移走：`val r = a ?: b`、`if (c) b else P(3)`、`if (c) { val q = p }`。

前端按规则拒绝、本片不变：`k.g[0].add(x)` 与变量下标（L0135）；`ms[0]["b"]`、`"a" in ms[0]`、`when` 候选 `l[0]`（L0136）；
`borrow val x = ms[0].requireValue("a")`（L0162）；`println(ms[0].requireValue("a"))` 直接传参（L0164）；
`g` 存活期间读取被 `f` 独占借用的 `c`（L0135）。

## 验收

`native_cli adjacent_gaps`（10 例）均跑单文件与项目两个入口：用 `deinit` 输出核对析构次序，用带输出的下标与键核对只求值一次，
含 `return`、`break`、`continue`、`?` 放弃，以及仍须拒绝的写法。

以下测试原先断言这些写法被拒绝，现改为断言通过完整 SSA 校验：
`resource_lambdas_without_a_dispatch_*`、`dispatched_*_sibling_*`（各 1，核对析构处数）、`evaluated_nested_lambda_*`、
`unit_lambda_formed_nullable_map_preflight_keeps_nested_scope_boundary`、`nullable_string_when_*_selectors`（可空候选仍拒绝）。
`unit_resource_deinit_rejects_unimplemented_resource_shapes` 移去未调用的 `move` 闭包一行；
`frontend_diagnostics_and_unsupported_source_do_not_write_objects` 的不支持样例改用 mutating closure。
`native_cli` 中 5 例由断言 `UnsupportedNode` 改为核对两个入口的输出：`a_sibling_element_is_replaced_through_a_field_or_inout`、
`deeper_nesting_and_proof_carrying_captures`（7 段源码）、`nested_owned_elvis_*` 的泛型一段（lambda 一段仍拒绝）、
`thread_spawn_runs_only_its_own_resource_lambda`、`an_exclusive_receiver_is_lent_to_a_callback`（`own` 接收者仍拒绝）。

## 本地实测

macOS arm64；只选相关用例，其余交给 PR 的 CI；Linux 与 `frozen_project_routes` 未运行。

- `lang-codegen --lib`（`loan-observation-test-support`）：4634 通过，5 失败，152 忽略。失败的 5 条即
  [SPEC-1564](1564-v1-exit-joins-and-case-payloads.md) 所列，基点同样失败。
- `lang-frontend` 全部测试目标：5003 通过，1 失败，31 忽略；失败的 `result_rhs_complement_keeps_adjacent_rejections` 在基点同样失败。
  `phase2_replay` 971 例通过。
- `native_cli` 相关过滤分两轮：中间版本 1115 例，最终代码 509 例。共 5 例失败，都是上面改写的旧断言，改写后重跑通过；忽略 6 例（原有）。
  中间版本之后只改了闭包捕获 `inout this`、闭包借用期间的字段读取与报错种类，其余用例未在最终代码上重跑。
- `project_cli`、`borrow_cursor_cli` 与影子、所有权等 8 个 CLI 目标的相关过滤：139 例通过，忽略 5 例（原有）。
- 所有权影子门禁 `check_ownership_shadow.py`：2442 个函数一致，0 分歧。
- clippy、`cargo fmt --check`、`check_docs.py`、`check_known_limitations.py`、`check_rust_sizes.py` 通过。
- `leaks --atExit`：验收用例中的 67 个程序均为 0 泄漏。
- 12–16 层嵌套的闭包、`when` 候选、临时字段实参、元素内 Map、兄弟元素循环与 Elvis 链，单例构建加运行在 0.8–1.1 秒，未见指数增长。

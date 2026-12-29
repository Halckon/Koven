# SPEC-1568：剩余来源与写入位置

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对元素内容器的写入、下标中的 `?`、块内绑定返回借用的调用、只读捕获另一个闭包，或临时对象字段的直接使用如何原生生成时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | [SPEC-1563](1563-v1-place-and-temporary-operands.md)、[SPEC-1566](1566-v1-borrow-aliases-and-payload-loans.md)、[SPEC-1567](1567-v1-closure-forwarding-and-capture.md) |
| 所属 Phase | 3–4 |
| 路线图 | [N04、N08](../../roadmap/by-stage.md) |
| 规范 | [Guide 07](../../guide/07-calls-lambdas-closures.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md)、[Guide 12](../../guide/12-collections-destructuring.md)；不改语言语义 |

前几片留下的 7 种写法：`kovenc check` 通过，`kovenc build` 报 `UnsupportedNode`。

## 范围

| 写法 | 原因 | 现在 |
|---|---|---|
| `println(mk(4).n.toString())`，`mk` 为函数或函数值 | 父对象析构登记在外层调用返回处，只认读取处 | 支持；分组与 `if` 选出的父对象同样 |
| `g[1].add(x)`、`g[1][0] = x`、`ms[0].put(k, v)`、`ms[0][k] = v` | 修改操作只认局部与字段 | 元素内的容器都可写，含多层元素、`inout` 与 `this` 字段；遍历 `g[0]` 时可写 `g[1]` |
| `h.names[ix()?]`、`xs[ix()?].s` | `?` 的失败边不归还为求下标借用的字段 | 失败边先归还借用，再按登记析构 |
| `if (c) { borrow val i = h.it() }`；`borrow val j = m; borrow val v = j.requireValue("a")` | 选路线前的全函数控制流检查 | 支持，也可放在循环、`when` 与闭包内 |
| `val g = { f() + 1 }` | 函数类型不含环境布局 | 布局取自 `f` 的初始化式；可捕获多个、可逐层捕获、可传给回调形参 |
| `mk().s?.clone()`；`mk().s` 传给 `String?` 形参 | 不认临时父对象 | 父对象保留到调用完成 |
| 全可复制枚举以 `borrow`、`inout` 传入后 `borrow val n = e.n` | 就地判型只认 MoveOnly 枚举 | 支持；值读取仍复制 |

嵌套元素的只读借用 `println(gs[0][1])` 与 `gs[0][1].clone()` 一并接通。

## 决定

- **元素内的写入**：验证器只允许经局部、`inout` 形参或独占字段修改容器。因此先用空容器换出该元素，修改后换回，
  其间元素不可见，也不会提前退出。`List` 的空容器不分配内存；`Map` 每次写入多一次空表分配。
  若要去掉这次分配，须让验证器接受对元素的独占借用，另行决定。
- **块内绑定**：旧降级路径对来自调用的借用一律拒绝，全函数控制流检查只对它有意义。借出对象或字段中 `String` 的绑定
  跳过这项检查，由 Refine 与 SSA 验证器核对；借出整个 `String` 或 `RangeView` 的绑定不变。
- **只读捕获**：外层环境存放内层闭包的视图（ADR-0034），上级借用在外层闭包析构后归还。
  原先只认一种三句程序的专用路径由此取代。`f` 须是 `val`。

SSA 验证器与所有权影子内核都没有放宽。

## 仍不支持

以下写法前端接受，原生生成报 `UnsupportedNode` 或 `MissingFact`：

- 经字段遍历时写兄弟元素：`for (x in k.g[0]) { k.g[1].add(x) }`，与[已知限制](../../tutorials/known-limitations.md)同类；
- 嵌套闭包捕获外层闭包已捕获的闭包：`val g = { val h = { f() + 1 }; h() }`；
- 只读捕获 `var` 绑定的闭包：没有唯一布局；
- 捕获一个修改外部变量的闭包：`val f = { c += 1 }; val g = { f() }`；
- 读取元素内 `Map`：`println("${ms[0].requireValue("a")}")`；
- 临时父对象的非空 `String` 字段传给 `String?` 形参：`show(mk().n)`，先写 `val p = mk()`。

`g[i].add(x)`（遍历 `g[0]`、下标非常量）与 `val` 的 `List<MutableList<Int>>` 元素写入由前端以 L0135、L0134 拒绝，
`hs[0].xs.add(x)`、`ms.requireValue("a").add(x)` 以 L0164 拒绝，本片不变。

## 验收

`native_cli remaining_sources`（8 例）均跑单文件与项目两个入口：用 `deinit` 输出核对析构次序，用带输出的下标核对只求值一次，
含 `return`、`break`、`continue`、`?` 放弃，以及仍须拒绝的写法。

以下测试原先断言这些写法被拒绝，现改为断言通过完整 SSA 校验：
`borrowed_field_comparison_*`（2）、`call_borrow_local_outlives_a_following_loop`、
`unit_callable_plan_function_valued_capture_needs_an_immutable_initializer`（`var` 仍拒绝）。

## 本地实测

macOS arm64；只选相关用例，其余交给 PR 的 CI；Linux 与 `frozen_project_routes` 未运行。未改 `lang-frontend`，因此没有重跑它的测试与
`phase2_replay`。

- `lang-codegen --lib`（`loan-observation-test-support`）：4633 通过，5 失败，152 忽略。失败的 5 条即
  [SPEC-1564](1564-v1-exit-joins-and-case-payloads.md) 所列，基点同样失败。之后只移动了一个辅助函数并删去一个未用导入，
  只重跑了相关过滤。
- `native_cli` 相关过滤 1150 例、`project_cli` 相关过滤 87 例、`borrow_cursor_cli` 11 例、`range_project_cli` 50 例通过，
  忽略 9 例（原有）；其中包含断言 `UnsupportedNode` 的旧用例。
- clippy、`cargo fmt --check`、`check_docs.py`、`check_known_limitations.py`、`check_rust_sizes.py` 通过。
- `leaks --atExit`：本片 10 个组合程序与 19 个抽样程序均为 0 泄漏。
- 逐层嵌套 16 层的下标、`?` 下标、临时对象与闭包捕获，构建加运行在 1.5–2.3 秒，未见指数增长。

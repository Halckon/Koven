# SPEC-1571：元素来源、回调形参、可空候选与元素实参的剩余写法

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对遍历元素的容器字段、`withValue` 接函数形参、`inout` 可空值、`when` 的可空候选、枚举成员或 `own` 接收者的捕获，或把容器元素交给 `inout` 形参如何原生生成时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | [SPEC-1569](1569-v1-adjacent-gaps.md) |
| 所属 Phase | 3–4 |
| 路线图 | [N04、N08](../../roadmap/by-stage.md) |
| 规范 | [Guide 06](../../guide/06-blocks-control-flow.md)、[Guide 07](../../guide/07-calls-lambdas-closures.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md)、[Guide 12](../../guide/12-collections-destructuring.md)；不改语言语义 |

[SPEC-1569](1569-v1-adjacent-gaps.md) 列出的剩余写法：`kovenc check` 报内部错误，或 `check` 通过而 `kovenc build` 失败。

## 范围

| 写法 | 原因 | 现在 |
|---|---|---|
| `for (x in ps[0].xs) { ps[1].n += x }` | 来源位置只认局部与字段 | 元素的字段可作来源，含 `Map` 字段、`this`、`inout`；另一个常量下标的元素可同时改写 |
| `for (x in ps[0].xs[0])`、`for (x in mk()[0].xs)` | 同上，`check` 报内部错误或 `deferred` | 尚不支持，改报 L0164 |
| `m.withValue("a", f)`，`f` 为函数形参或捕获的函数值 | `map.with_value` 只收具体闭包 | 先判断键是否存在，再借出槽位调用函数视图；键只求值一次 |
| `o ?: 7`，`o` 为 `inout Int?` | Elvis 左侧排除 `inout` | 每次读取当前值 |
| `when (s) { l.opt -> … }`；`inout s: String?` 作主体 | 候选要求非空；主体要求共享借用 | 按 `==` 的可空相等比较；可空标量候选同样 |
| 枚举成员的 `{ item.n }`、`{ this.item.n }` | 省略 `this` 的载荷不产生捕获 | 捕获当前接收者，读取处就地核对判别值；`inout fun` 与 `own fun` 同样 |
| `println(item)`，`item` 为省略 `this` 的载荷 | 实参位置只认字段符号，`check` 报内部错误 | 与 `this.item` 是同一位置 |
| `own fun` 的闭包只读捕获 `this` | 捕获排除自有接收者 | 就地共享借出，闭包结束后才析构接收者 |
| `f(&xs[i])`、`f(&k.g[i])`，形参为 `inout` | 只支持数值 `Array` | 任意元素类型；下标按实参次序求值一次，其余实参就绪后才独占元素；遍历 `k.g[0]` 时可传 `&k.g[1]` |

SSA 验证器与所有权影子内核都没有放宽，Guide 没有改动。

## 决定

- **两个常量下标**：Guide 12 以“容器身份 + 索引”识别元素，索引确定不同时可以同时借用，因此第一条应接受。
  元素之内的字段仍按整个元素保守借用（SPEC-1380），`ps[0].n += x` 继续报 L0135。
- **可空候选**：Guide 06 规定普通条件按 `subject == condition` 检查，`String` 与 `String?` 可以比较，因此允许。
- **`withValue` 的函数视图**：不改验证器，代价是键存在时多一次查找。具体闭包仍走原操作。

## 仍不支持

- **`own` 函数形参**：`fun ap(own f: () -> Int)` 收 `move` lambda、无捕获 lambda 或函数引用。
  [ADR-0034 §4](../../adr/accepted/0034-refine-closures-and-callable-views.md) 明确要求在新决定之前拒绝，本片不代为决定；
- 带 `deinit` 的值只在一条路径上移走，见下节；
- 绑定到局部的 mutating closure、其中再写 lambda（[ADR-0036](../../adr/proposed/0036-exclusive-closure-capture-storage.md)，待接受）；
- 写兄弟元素的循环体内整体使用根对象 `show(k)`、调用根对象的隐式 `this` 方法、闭包捕获根对象；
- 字段容器的两个元素同时作一次调用的实参：`two(&k.g[0], &k.g[1])`、`mix(&k.g[0], k.g[1])`；局部与 `inout` 容器可用；
- 判空后的可空容器：遍历它的一个元素时改写另一个（原为 `InvalidModel`，现为 `UnsupportedNode`）；
- 元素上的 `inout` 方法调用 `g[1].hit(3)`；
- 遍历元素字段时对兄弟元素字段中的容器调用变异方法 `ps[1].xs.add(x)`、元素之内元素的来源 `ps[0].xs[0]`（L0164）；
- `String?` 主体收窄后作扩展接收者或嵌在更大的表达式里：`else -> s.byteLength()`、`else -> { val n = len(s); … }`；
- `(o ?: V(4)).a`；`Int?` 主体配 `Int?` 候选；枚举主体配变量或可空候选。

前端按规则拒绝、本片不变：`&xs[i]` 与正被遍历的同一元素或变量下标（L0135）；实参内再读同一元素 `b(&g[1], g[1].n)`（L0135）；
`move` 闭包捕获 `this` 或其载荷（L0138）；未证明 case 时读取载荷（L0113）。

## 只在一条路径上移走的资源（调查）

- **规定**：Guide 10 要求资源在词法作用域末尾按声明逆序析构，或在转移处提前结束；分支合流时“某条路径已移动时该路径不析构”，
  证明不了时“延迟到最近共同安全边界，不能提前析构”。因此没有移走的路径须留到作用域末尾才析构，合流之后只有运行时才知道是否仍持有。
- **现状**：析构规划的 `merge_resource_states` 遇到只在部分前驱持有的资源就登记 `ResourceLifetime`，整个单元以 `deferred codegen facts` 拒绝。
  原因是析构事实只有“在此点析构”，没有“若仍持有则析构”。纯内存值可在未移走的分支末尾提前析构，所以不受影响。
- **先例**：[析构义务提案 §4](../../proposals/drop-obligation-model.md) 于 2026-11-15 裁定用析构标志；没有对应的已接受 ADR。
- **建议**：先立 ADR 固定表示，再开 Spec。可优先评估“合流处把值包成隐藏的可空槽”：移走的前驱写入空值，
  其他前驱写入原值，作用域末尾析构这个 `T?`。它复用已有的可空布局、移动规则与析构，验证器不需要新规则；
  代价是没有空值表示的类型多一个存在位。循环内移走循环外的值继续拒绝，提前退出需要同样的条件析构。

## 验收

`native_cli remaining_expressions`（10 例）均跑单文件与项目两个入口：用 `deinit` 输出核对析构次序，用带输出的下标与键核对只求值一次，
含 `return`、`break`、`continue`、`?` 放弃，以及仍须拒绝的写法。

`nullable_string_when_lends_exclusive_selectors_and_rejects_nullable_ones` 原先断言可空候选 `key: String?` 返回 `UnsupportedNode`，
改名为 `nullable_string_when_lends_exclusive_and_nullable_selectors`，并断言通过完整 SSA 校验。
`owned_receiver_captures_stay_rejected` 的 `own` 接收者一段改为核对两个入口的输出，改名为
`an_owned_receiver_is_lent_and_never_moved_into_a_closure`；`move` 闭包一段仍断言 L0138。

## 本地实测

macOS arm64；只选相关用例，其余交给 PR 的 CI；Linux、`native_cli` 全量与 `frozen_project_routes` 未运行。

- `lang-codegen --lib`（`loan-observation-test-support`）：4634 通过，5 失败，152 忽略；失败的 5 条即 SPEC-1569 所列，基点同样失败。
- `lang-frontend` 全部测试目标：5003 通过，1 失败，31 忽略；失败的 `result_rhs_complement_keeps_adjacent_rejections` 在基点同样失败。
  `phase2_replay` 971 例通过。
- `native_cli` 相关过滤：751 例中 1 例失败，即上面改写的旧断言，改写后所在模块 5 例通过；忽略 4 例（原有）。
- `project_cli` 相关过滤 94 例通过，忽略 3 例；`borrow_cursor_cli` 与影子、所有权等 8 个 CLI 目标 90 例通过，忽略 2 例。
- 所有权影子门禁 `check_ownership_shadow.py`：2442 个函数一致，0 分歧。
- clippy、`cargo fmt --check`、`check_docs.py`、`check_known_limitations.py`、`check_rust_sizes.py` 通过。
- `leaks --atExit`：52 个程序均为 0 泄漏。
- 16 层的 Elvis 链、嵌套闭包、嵌套元素实参、连续 `withValue`、嵌套循环与 `when` 候选，单例检查、构建加运行 2.6–3.3 秒，
  4 层为 2.5–2.7 秒，未见指数增长。

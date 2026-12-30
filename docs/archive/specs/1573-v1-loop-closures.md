# SPEC-1573：循环内的可写闭包、判空后的 `inout` 改写与 MoveOnly 枚举候选

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对循环内直接传入的可写闭包、可写闭包捕获拥有型变量、判空后的 `inout` 可空主体原地改写、较长字段链的独占接收者、给临时值的字段赋值，或 MoveOnly 枚举的整体判等候选如何处理时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | [SPEC-1572](1572-v1-element-receivers.md) |
| 所属 Phase | 3–4 |
| 路线图 | [N04、N08](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md)、[Guide 06](../../guide/06-blocks-control-flow.md)、[Guide 07](../../guide/07-calls-lambdas-closures.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md)；不改语言语义 |

[SPEC-1572](1572-v1-element-receivers.md) 列出的剩余写法：`kovenc check` 通过，而 `kovenc build` 以 `UnsupportedNode` 失败。

## 范围

| 写法 | 原因 | 现在 |
|---|---|---|
| `for (i in 0..<3) { ap({ m = m + i }) }` | 直接传入的可写闭包只准入循环外的调用点 | `for`、`while`、嵌套循环与遍历容器都可用，前后可有 `break`、`continue`、`return` 与 `?`；每次迭代重新借出并归还 |
| `ap({ s = s + "x" })`、`ap({ p = P(2) })` | 可写捕获只收标量 | `String`、对象、容器、枚举、含资源的值类及其可空形式；旧值恰好析构一次 |
| `ap({ p = null }); if (p == null) …` | 被闭包捕获的 `var` 没有收窄事实，判空比较只认临时值 | 只读重借一次并读取空标记，分支内不收窄 |
| `fun f(inout g: MutableList<R>?) { if (g != null) { g.add(r(3)); g[1].n += 3 } }` | 改写须取出载荷，`inout` 形参不拥有它 | 换入 `null` 取出载荷，改写后立即放回；对象、数组、Map、循环与提前返回相同 |
| `o.k.g[0].label(o.s)`、`lab(&o.y.a, o.t)`、`o.y.a.label(o.t)` | 两层以上字段链独占整个根 | 只借首个字段，根的其他字段可同时借用 |
| `when (m) { other -> …; E.A(p) -> … }`，`m` 为 MoveOnly 枚举 | 只收无载荷 case | 借用两侧比较整个值，两侧都不移动 |

另外两处原有错误一并改正：

- `mk().a = 5`、`(o ?: V(4)).a = 5`、`o!!.a = 5`：`check` 误放行，现报 L0134；
- `o.a.label(o.s)`（自有局部的直接字段作接收者）原以 `InvalidModel` 失败，现可用。

SSA 验证器与所有权影子内核都没有放宽，Guide 没有改动。

## 决定

- **临时值的字段**：Guide 10 规定 mutation 只对 mutable place 合法，而 temporary 不是 mutable place；`&mk().a` 与 `mk().hit()` 已按此报
  L0134。赋值沿用同一规则与既有的“assignment target is not a mutable place”诊断，不新增错误码。
- **MoveOnly 枚举候选**：Guide 03 规定枚举的全部载荷满足 `Equatable` 时可以 `==`，两侧都以 Borrow 读取，Guide 06 规定普通条件按
  `subject == condition` 检查，因此应当接受。载荷含普通 `class` 时仍报 L0107。前端原先在主体表达式之后就析构不再使用的具名主体；现在
  有整体判等候选时，主体保留到最后一次比较，在选中或落空的边上析构。只含 `is C` 与无载荷 case 的 `when` 不变。候选中移动主体由前端报 L0135。
- **取出载荷**：取出与放回之间没有其他求值，因此提前返回、`?` 与 abort 都看不到换入的 `null`。
- **判空的 `inout` 主体**：验证器只允许共享借用建立非空视图，所以判空先只读重借，视图结束时一并归还；分支汇合后重新判空。
- Guide 07 只允许可写闭包写入本函数的局部 `var`：`ap({ p.n += 1 })`、`ap({ z.hit() })`、在可写闭包内再传可写闭包仍报 L0135。

## 仍不支持

- 可写闭包：回调函数返回 `String` 或对象（`fun aps(f: () -> Unit): String`）、同时读取 `this` 的字段（`ap({ m += k })`）、闭包体内再形成
  只读 lambda；
- `inout` 可空主体的 `borrow val b = g`；元素作共享接收者 `g[0].get()`、`when (g) { null -> …; else -> … }`、`g?.method()` 与 `g?.size` 已由 [SPEC-1575](1575-v1-nullable-value-places.md) 接通；
- 接收者与实参共用字段链的首个字段：`o.k.g[0].label(o.k.name)`；判空后的可空根 `lab(&o.y.a, o.t)`，`o: YY?`；
- MoveOnly 枚举的整体判等候选，主体为 `inout` 形参、字段（`when (c.f)`）或可空枚举，或候选为字段；
- [SPEC-1572](1572-v1-element-receivers.md) 所列的 `own` 函数形参、绑定到局部的 mutating closure 与只在一条路径上移走的资源。

## 验收

`native_cli loop_closures`（11 例）均跑单文件与项目两个入口：期望输出含 `deinit`，同时固定析构次序与次数；带输出的操作数固定只求值一次；
含仍须拒绝的写法。十六层嵌套的循环、判空与候选另设时限。

以下旧断言随能力改变：

- `element_receivers::unsupported_element_neighbours_fail_without_output` 移去判空后的 `inout` 改写与 MoveOnly 枚举候选两例；
- `generic_mutating_callback` 的两条 `String` 捕获拒绝对照（`forEach`、`fold`）改为核对输出，改名为
  `a_mutating_callback_captures_a_string` 与 `stdlib_fold_callback_captures_a_string`；
- `enum_candidates_compare_values_except_whole_move_only_owners` 的 MoveOnly 整体判等一例改为通过完整 SSA 校验，改名为 `enum_candidates_compare_whole_values`；
- `inout_nullable_class_without_a_shared_non_null_proof_keeps_the_per_family_path` 原先断言不进入细化层，改名为
  `a_tested_inout_nullable_class_lends_its_payload` 并断言生成成功；
- `unit_nested_field_assignment_routes_through_refine_and_keeps_boundaries` 移去 `mk().inner.v = 5`：前端已报 L0134。

## 本地实测

macOS arm64；只选相关用例，其余交给 PR 的 CI；Linux、`native_cli` 全量与 `frozen_project_routes` 未运行。

以下均在合入 [SPEC-1574](1574-v1-element-inner-containers.md) 之后的代码上运行，`leaks` 除外：

- `lang-codegen --lib`（`loan-observation-test-support`）：4634 通过，5 失败，152 忽略；失败的 5 条即 [SPEC-1569](1569-v1-adjacent-gaps.md) 所列，基点同样失败。
- `lang-frontend` 全部测试目标：5007 通过，1 失败，31 忽略；失败的 `result_rhs_complement_keeps_adjacent_rejections` 在基点同样失败。
  `phase2_replay` 972 例通过。
- `native_cli` 相关过滤 570 例通过，忽略 4 例；影子、所有权等 9 个 CLI 目标 108 例通过，忽略 2 例。
  合入前另跑过一轮更宽的 1109 例，6 例失败：两条过期的拒绝断言（见上）、一条新用例的期望写错，以及三条真实回归——被捕获可空变量的
  判空误接管了省略 `this` 的字段 `r == null`——修正后均通过。
- 所有权影子门禁 `check_ownership_shadow.py`：2442 个函数一致，0 分歧。
- clippy、`cargo fmt --check`、`check_docs.py`、`check_known_limitations.py`、`check_rust_sizes.py` 通过。
- `leaks --atExit`（合入前的代码）：165 个探针程序均为 0 泄漏。
- 4、8、12、16 层嵌套的检查、构建加运行 CPU 时间：循环内闭包 2.2、1.8、2.1、2.2 秒，判空改写 2.4、2.5、2.6、3.3 秒，
  枚举候选 2.3、2.3、2.4、3.0 秒，三者合在一个程序 2.1、2.7、3.4、4.7 秒，不是逐层翻倍。

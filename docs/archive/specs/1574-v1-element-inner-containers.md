# SPEC-1574：元素之内的容器与对象

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `ps[1].xs.add(x)`、`ps[1].xs[0] = 1`、`ps[1].r.hit(3)`、`f(&ps[1].n)` 或 `for (x in ps[0].xss[0])` 如何检查与原生生成时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | [SPEC-1572](1572-v1-element-receivers.md) |
| 所属 Phase | 3–4 |
| 路线图 | [N08](../../roadmap/by-stage.md) |
| 规范 | [Guide 10](../../guide/10-ownership-borrowing-drop.md)、[Guide 12](../../guide/12-collections-destructuring.md)；不改语言语义 |

[SPEC-1380](1380-v1-element-field-access.md) 与 [SPEC-1572](1572-v1-element-receivers.md) 列为未纳入的写法：容器元素的字段本身是容器或对象。
原先由前端报 L0164 或 `ownership analysis contains deferred codegen facts`。

设 `class P(var xs: MutableList<Int>, var r: R, var rs: MutableList<R>, var n: Int, var xss: MutableList<MutableList<Int>>, var m: MutableMap<String, Int>)`、`val ps: MutableList<P>`。

## 范围

| 写法 | 现在 |
|---|---|
| `ps[1].xs.add(x)`，以及 `clear`、`removeAt`、`insertAt`、`swap`、`put`、`remove` 等内建改写 | 可用 |
| `ps[1].r.hit(3)`、`ps[1].rs[0].hit(3)`，`hit` 为 `inout fun` | 可用；下标先于实参求值 |
| `ps[1].xs[0] = v`、`op= v`、`ps[1].xss[0][0] = v`、`ps[1].m[k] = v`、`ps[1].rs[0].n = v` | 可用；旧值恰好析构一次 |
| 读取 `ps[1].rs[0].n`、`f(ps[1].rs[0])`、`ps[1].rs[0].show()`、`ps[1].xss[0].size` | 可用；`ps[1].xs[0]` 原已可用 |
| `for (x in ps[0].xss[0])` | 可用；循环内可改写另一个常量下标的元素 |
| `f(&ps[1].n)`、`f(&ps[1].r)`、`f(&ps[1].xs)`、`f(&ps[1].xs[0])`、`f(&ps[1].r.n)` | 可用 |

`ps` 可以是局部、`h.ps`、`o.h.ps`、`this.ps`（含省略 `this`）、`inout` 形参与判空后的可空绑定；元素之内可以继续嵌套元素，层数不限。

## 所有权规则

沿用 SPEC-1380：place 模型不变，借用与冲突按**最外层元素** `ps[i]` 登记，字段与内层下标由后端从表达式重新投影。

- 常量下标不同的两个元素不重叠：`ps[1].xs.add(ps[0].n)`、`two(&ps[0].xs, &ps[1].xs)` 可用。
- 同一元素之内一律算重叠，结果与 `g[1].hit(g[1].n)` 相同：`ps[1].r.hit(ps[1].n)` 报 L0135（默认的 Borrow 形参保持到调用返回，Guide 10）；
  `ps[1].xs.add(ps[1].n)` 可用，因为 `add` 的形参是 `own`，实参先复制（两阶段借用）。`two(&ps[0].xs, &ps[0].xss[0])` 报 L0135。
- 沿途任一层是 `List`，或作 `inout` 的字段是 `val`，报 L0134。原先 `g[0][0] = v`（外层 `List`）误放行并在原生构建失败，一并改正。
- 求值下标、实参或右值期间改写外层容器报 L0135。方法接收者与 `inout` 实参由元素上的借用保证；
  `ps[1].xs[i] = v` 与 `ps[1].m[k] = v` 的下标、键与右值求值期间另设防护，只拒绝改写 `ps` 或更外层的位置。
  Guide 12 允许 `container[i] = v` 的右值改写 `container` 自身，因此 `ps[1].xs[0] = { … ps[1].xs.add(3) … }` 仍合法；
  右值整体替换 `ps[1]` 也合法，写入落在替换后的元素。

后端在提交写入前按下标重新投影并检查边界，不持有跨越用户代码的元素地址。各层下标按源码顺序求值一次；外层先检查边界，再求值内层下标。
后续下标为字面量或名字时，相邻的边界检查合并到同一次借用，避免编译时间随层数的三次方增长。

SSA 验证器与所有权影子内核没有放宽。影子投影把 `&ps[1].n` 映射为整个元素的独占借用；元素之内的独占方法接收者、内建改写与内层元素的写入
没有对应操作，明确报范围外。

## 仍不支持

- `value class` 的字段作独占位置：`ps[1].v.xs.add(3)`、`inc(&vs[0].n)`；局部 `v.xs.add(3)`、`inc(&v.n)` 同样不支持（`UnsupportedNode`，原有缺口）；
- 元素或元素之内的位置作 `replace`、`swap` 的实参：`replace(&g[0], r)`、`swap(&ps[0].r, &ps[1].r)`（`UnsupportedNode`；前者为原有缺口）；
- 直接的 MoveOnly 元素作借用接收者 `s[1].show()`（`UnsupportedNode`，原有缺口）；元素之内的 `ps[1].rs[0].show()` 可用；
- 泛型函数内对 `MutableList<G<T>>` 的元素写入：`fun <T> f(inout g: MutableList<G<T>>) { g[0].n = 5 }`（原有缺口）；
- 临时容器 `mk()[0].xs.add(3)`、`mk()[0].rs[0].n`（L0164），`mk()[0].xs[0] = 1`（`deferred`）；
- 同一元素的两个不同字段同时借用、`borrow val q = ps[1].rs[0]`；
- 闭包内改写捕获的容器的元素：`ap({ ps[1].xs.add(3) })`（L0135，原有规则）。

## 验收

- `native_cli element_inner_containers`（8 例）均跑单文件与项目两个入口：八种容器来源跑同一段程序；用 `deinit` 输出核对析构次序，
  用带输出的下标与实参核对次序与只求值一次；越界的中止信息；`return`、`break`、`continue` 退出；反例；十六层嵌套另设时限（300 秒，只排除逐层翻倍）。
- `lang-frontend --test ownership_element_inner_access`（4 例）：四种容器来源得到相同诊断码。
- `phase2_replay` 的 `general_element_access::fields` 增加 `&xs[0].n` 的对照与范围外形状。

以下旧断言随能力改变：

- `element_place_internal_errors::element_root_field_receiver_borrows_but_rejects_inout` 改名为 `element_root_field_receiver_is_lent_in_place`，核对 `hs[0].tag.bump()` 的输出；
- `element_fields` 的 `bump(&xs[0].n)` 改用 `List` 并断言 L0134；`element_receivers` 移去 `g[1].xs.add(4)` 报 L0164 的一例；
- `remaining_expressions::conflicting_forms_stay_rejected` 的 `for (x in ps[0].xs[0])` 改为同一元素的冲突（L0135）；
- `accepted_source_lowering::unnamed_element_fields_are_rejected_with_a_location` 的 `hs[0].names[0]` 改用临时容器，并另核对具名容器的输出；
- 以 `holders[0].items[0] = 1` 作“暂缓事实”样本的六处测试（`lang-frontend` 四处、`lang-lsp`、`project_basic_ownership` 夹具）改用临时容器 `make()[0].items[0] = 1`。

## 本地实测

macOS arm64；只选相关用例，其余交给 PR 的 CI；Linux、`native_cli` 全量与 `frozen_project_routes` 未运行。

- `lang-codegen --lib`（`loan-observation-test-support`）：4634 通过，5 失败，152 忽略；失败的 5 条即 [SPEC-1569](1569-v1-adjacent-gaps.md) 所列，基点同样失败。
- `lang-frontend` 全部测试目标：5007 通过，1 失败，31 忽略；失败的 `result_rhs_complement_keeps_adjacent_rejections` 在基点同样失败。
  `phase2_replay` 972 例通过。`lang-lsp` 439 例通过。
- `native_cli` 相关过滤：1120 通过，1 失败，忽略 6 例；失败的是十六层嵌套的时限，机器繁忙时用时 67 秒，原限 60 秒，放宽后重跑 `element_inner_containers` 8 例通过。
  `project_cli` 相关过滤 95 例通过，忽略 3 例；`borrow_cursor_cli` 与影子、所有权等 9 个 CLI 目标 108 例通过，忽略 2 例。
- 所有权影子门禁 `check_ownership_shadow.py`：2442 个函数一致，0 分歧。
- clippy、`cargo fmt --check`、`check_docs.py`、`check_known_limitations.py`、`check_rust_sizes.py` 通过。
- `leaks --atExit`：395 个探针程序中 394 个为 0 泄漏，另一个按预期以 `error("x")` 中止，不产生报告。
- 单条深层语句 15 层与 4 层的检查、构建加运行均为 2–3 秒。十条语句同在一个函数时，4、8、12、16 层的 CPU 时间为 2.5、4.6、9.7、19.3 秒，
  随层数按多项式增长，不是逐层翻倍。

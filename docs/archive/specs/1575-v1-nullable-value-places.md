# SPEC-1575：值类字段、元素交换与可空主体

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `v.xs.add(3)`、`inc(&v.n)`、`replace(&g[0], r)`、`swap(&ps[0].r, &ps[1].r)`、`s[1].show()` 或 `inout` 可空主体如何原生生成时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | [SPEC-1573](1573-v1-loop-closures.md)、[SPEC-1574](1574-v1-element-inner-containers.md) |
| 所属 Phase | 4 |
| 路线图 | [N08](../../roadmap/by-stage.md) |
| 规范 | [Guide 10](../../guide/10-ownership-borrowing-drop.md)、[Guide 12](../../guide/12-collections-destructuring.md)；不改语言语义 |

两份基点列为「仍不支持」的写法：`kovenc check` 通过，`kovenc build` 报 `UnsupportedNode`。本片只改后端，前端、SSA 验证器与影子内核没有改动。

## 修正的误编译

局部值类的 `v.n += 1` 原先能够构建，却只改写一份副本，写入丢失：

```kotlin
value class C(var n: Int, var m: Int)
fun main() { var v = C(1, 2); v.n += 1; println("${v.n}") }   // 原先输出 1，现在输出 2
```

`inout` 形参与 `this` 上的同一写法原本正确。`v.n = 5` 原先报 `UnsupportedNode`。

## 范围

设 `value class L(var xs: MutableList<Int>, var s: String, var n: Int, var o: R?)`。

| 写法 | 现在 |
|---|---|
| 局部 `var v` 的 `v.xs.add(3)`、`v.xs[0] = 1`、`inc(&v.n)`、`v.r.hit(3)`、`v.n = 5`、`v.n += 1`、`two(&v.n, &v.xs)`，字段类型不限 | 可用；判空后的 MoveOnly `var v: V?` 相同 |
| 值类在元素、对象字段、`inout` 形参或 `this` 中，字段可复制：`inc(&vs[0].n)`、`two(&c.n, &c.m)` | 可用 |
| 同上，字段为 MoveOnly：`ps[1].l.xs.add(3)`、`push(&l.xs, 4)` | 值类的每个字段都能造出空的占位值时可用，见下 |
| `replace`、`swap` 的操作数为元素、元素之内的字段、多层字段、值类字段、泛型对象的字段 | 可用；容器可以是局部、字段、`this` 的字段、`inout` 或判空后的绑定 |
| MoveOnly 元素作共享接收者：`s[1].show()`、判空后的 `g[0].get()`、`h.g[0].both(h.g[1], h.k)` | 可用；其余实参可以 `return`、`break`、`continue` |
| 类型实参自身含类型参数：`fun <T> f(inout g: MutableList<MutableList<T>>, own t: T) { g[0].add(t) }`、`g: List<List<T>>`、`MutableList<G<T>>` | 可用 |
| `inout g: P?` 的 `when (g) { null -> …; else -> … }`、`g?.get()`、`g?.size`、`s?.length` | 可用；分支内可改写、置空、提前返回 |
| 判空后 `inout` 容器的 `for (x in g[0]) { g[1].add(x) }` | 可用；循环内 `return`、`?` 先把载荷放回调用方 |

## 做法

- **值类字段**：验证器没有“从独占借用取内联字段的独占借用”。当前路径拥有的值拆成各字段，改写一个后按原次序重组；同一次调用的多个字段共用一次拆开。
  存放在别处的值类，可复制字段取出副本、用完写回；其余字段先以空的占位值换出整个值类，用完换回并销毁占位值。
- **交换**：下标按源码次序求值一次并检查边界，新值就绪后才独占位置，以一次 `ProjectedSwap` 与局部交换；旧值留在该局部，作为 `replace` 的结果。
  重叠或下标未知仍由前端报 L0135。
- **嵌套模板**：泛型实例逐层替换类型实参，但仍只查找前端已发布的类型，不在后端新建；未发布的组合报 `UnsupportedNode`。
- **`inout` 可空主体**：先只读重借再判空；遍历兄弟元素时，循环前取出一次载荷，正常出口与每个函数返回处放回。

## 仍不支持

- 存放在别处的值类含造不出占位值的字段（非空的类、`Box`、`Rc`、MoveOnly 枚举）时，它的 MoveOnly 字段作独占位置：
  `value class V(var xs: MutableList<Int>, var r: R)` 的 `vs[0].xs.add(1)`、`inout a: V` 的 `a.xs.add(1)`、`replace(&vs[0].r, R(3))`。
  需要给 SSA 增加“独占借用内联字段”的操作并由验证器证明；局部 `var v: V` 不受影响；
- 独占值类字段时，同时共享借用它的 MoveOnly 兄弟字段：`mix(&v.n, v.r)`、`for (x in v.xs) { inc(&v.n) }`；两层值类的 `two(&z.c.n, &z.c.m)`，`z` 为 `inout`；
- 判空后的可复制值类改写字段：`var v: C?` 的 `if (v != null) { v.n += 1 }`；
- 泛型值类含模板容器字段：`value class G<T>(var xs: MutableList<T>)`；普通泛型类含 `Map<String, List<T>>` 字段；嵌套的函数类型模板 `List<(T) -> T>`；
- 同一对象的两个字段互换新值：`replace(&h.a, h.b)`，`h` 为普通类的局部；直接读取结果的字段 `replace(&x, R(3)).n`（均为原有缺口）；
- 元素接收者的其余实参调用 `error("x")`：`s[1].plus(error("x"))`；
- 可写闭包的两处原有缺口，归 SPEC-1570：形参从未被调用（`fun ap0(f: () -> Unit) { }`），以及闭包之后还有其他实参（`ap0({ p = 5 }, 3)`）；
- [SPEC-1573](1573-v1-loop-closures.md) 所列的其余写法。

## 验收

- `native_cli value_class_places`（4 例）与 `value_place_primitives`（9 例）均跑单文件与项目两个入口：析构输出固定次序与次数，带输出的下标与实参固定求值次序且只求值一次；
  覆盖 `return`、`break`、`continue`、`?` 提前退出，仍须拒绝的写法，以及十六层嵌套（300 秒时限）。

以下旧断言随能力改变：

- `unit_plan_tests` 的三条“嵌套模板不得替换”（[SPEC-0275](0275-unit-generic-container-signatures.md) 的非目标）改为核对替换结果等于已发布类型，未发布时仍报 `UnsupportedNode`；
  `native_cli generic_map_params::nested_template_map_value_stays_structurally_rejected` 与 `loop_closures::unsupported_neighbours_fail_without_output` 改为正例；
  `unit_generic_container_native_rejections_preserve_outputs_and_canonical_arena` 的反例改用 `List<(T) -> T>`；
- `unit_field_replace_tests`、`field_replace_lower_tests` 的多层字段与泛型对象反例移到新增的正例；同一对象两个字段的反例保留；
- `unit_nested_field_assignment_routes_through_refine_and_keeps_boundaries` 改名，穿过值类的两例改为可用；
- `unit_root_primitive_projection_boundaries_remain_explicit` 改名，核对元素替换只有一次 `ProjectedSwap`；
- `nullable_when_inout_class_subject_rejects_at_unit_parameter` 改名并核对只读重借；`nullable_when_out_of_slice_sources_keep_exact_boundaries` 的 `inout-root` 改为可用；
- `ordinary_direct_prefix_scope_negatives_keep_exact_call_rejections` 移去元素实参一例，改由 `native_cli` 核对输出。

## 本地实测

macOS arm64；只选相关用例，其余交给 PR 的 CI；Linux、`native_cli` 全量、`project_cli` 与 `frozen_project_routes` 未运行。前端没有改动，未运行前端测试与影子门禁。

- `lang-codegen --lib`（`loan-observation-test-support`）：4636 通过，5 失败，152 忽略；失败的 5 条即 [SPEC-1569](1569-v1-adjacent-gaps.md) 所列，基点同样失败。
- `native_cli` 两批相关过滤：895 通过、1 失败，与 612 通过、1 失败、5 忽略；失败的是上列两条旧断言，改写后与两个新文件一同重跑：27 通过。
  `borrow_cursor_cli`：11 通过，2 忽略。
- clippy（`-D warnings`，`lang-codegen` 与 `lang-cli` 全部目标）、`rustfmt --check`、`check_docs.py`、`check_known_limitations.py`、`check_rust_sizes.py` 通过。
- `leaks --atExit` 抽样 55 个探针程序均为 0 泄漏。
- 十六层嵌套与八层相比：元素接收者链的检查、构建加运行均为 1.9 秒，值类字段链为 2.7 与 2.3 秒，不随层数翻倍。

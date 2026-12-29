# SPEC-1525：普通 `class` 的可空堆字段与可空借用实参

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `class H(val o: List<T>?)` 能怎样读写、具名值类能否传给 `T?` 形参时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `248468703` |
| 所属 Phase | 4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 06 收窄](../../guide/06-blocks-control-flow.md)、[Guide 09](../../guide/09-nullability-errors.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md)、[Guide 11](../../guide/11-copyability-layout-construction.md)；不改语言语义 |
| 布局依据 | [ADR-0017](../../adr/accepted/0017-nullable-handle-ssa-abi.md)、[ADR-0033](../../adr/accepted/0033-inline-nullable-representation.md) |

此前普通 `class` 的可空容器、Map、`Box` 与 `Rc` 字段建值即报 `UnsupportedNode`，`value class` 的同类字段可用。原因是运行时布局规划对普通 `class` 只登记了可空标量、String、对象与枚举字段；两份 ADR 已规定的布局没有接到这里。

## 目标与边界

字段类型为 `List<T>?`、`MutableList<T>?`、`Array<T>?`、`Map<K, V>?`、`MutableMap<K, V>?`、`Box<T>?`、`Rc<T>?` 之一：

- 以 `null` 或非空值建值，也可由 `T?` 变量、形参或构造实参里的早退给出。
- `h.o == null`、`h.o != null`、`when (h.o) { null -> …; else -> … }`，范围同 [SPEC-1393](1393-v1-n03-tested-fields.md)。
- `var` 字段整体赋值，含多层字段与 `inout` 方法内的 `this.o = v`；`replace(&h.o, v)` 交回旧值。
- 所有者移动、作可空局部、作 Elvis 左侧。析构恰好一次：先执行 `deinit`，再按声明的逆序析构字段；容器内元素逆序。

字段不收窄（Guide 06）。非空读取的实测结果：

| 写法 | 结果 |
|---|---|
| `h.o?.size`（容器与 Map），接收者可为 `this`、形参、局部、多层字段、循环绑定、已判空的 `H?` | 支持 |
| `borrow val o = h.o` 后判空：下标、遍历、`?.size`、`b.value` 作借用实参、`c.value.n` | 支持 |
| 传给 `T?` 借用形参：`f(h.o)` | 支持 |
| `h.o!!`、`h.o ?: x` | `L0132`：Guide 10 不允许把独占字段移出所有者；`h` 为借用形参时报 `L0133` |
| `if (h.o != null) { h.o.size }` | `L0165`：字段不收窄 |
| `h.o?.value`、`h.o?.isEmpty()` | `L0165`：`?.` 目前只解析到这些类型的 `size` |

判空借用的 `for` 体内 `return` 或 `?` 一并修复。此前循环借用晚于它依赖的判空视图归还，报 `InvalidModel`；形参与局部同样失败，Map 即使非空也失败。

### 具名独占值传给可空借用形参

`fun f(s: S?)`、`val s = S("a", r)`，`f(s)` 可用；`S` 可以是含 String 或资源的值类、同类枚举，或 Map。来源可以是局部、形参、字段、元素与循环绑定，同一值可多次借出。这些类型的可空形式带独立存在位，与非空形式布局不同。原生代码在栈上放一份带存在位的位拷贝供被调方只读，拷贝不拥有载荷，也不析构。因此只在被调方返回自有结果时准入，不让借用随结果逃出。

### `Box<T>?`、`Rc<T>?` 作 Elvis 左侧

`mk(1) ?: return`、`?: continue` 与自有后备值可用。

### 显式边界

除注明外报 `UnsupportedNode`；非空写法或局部、形参同样失败的，不是可空字段引起的。

- 借用的后备值：`println(nm(0) ?: s)`，`s` 为 String 形参，写 `s.clone()` 可用。左边自有、右边借用，汇合后的析构责任不同，现有汇合只接受自有值，本片不改。
- 泛型 `class` 的 `Rc<T>?` 字段，非空 `Rc<T>` 同样。
- MoveOnly 可空枚举形参判空后再按 case 区分：`when (e) { null -> …; is E.L -> … }`，见 [SPEC-1393](1393-v1-n03-tested-fields.md)。
- `when` 分支里读借用形参的载荷：`when (b) { null -> 1; else -> b.value.n }`，`b` 为 `Box<T>?` 或 `Rc<T>?`；改写 `if (b == null) { return 1 }` 可用。
- 自递归：`class N(val kids: MutableList<N>?)`、`class A(var b: Rc<A>?)`，归 SPEC-1524。
- 元素本身可空：`List<Int?>?`、`List<List<Int>?>?` 字段。
- 元素的可空字段作安全调用：`xs[1].o?.size` 在所有权检查阶段暂缓，`R?` 字段同样；先写 `for (h in xs)` 或传给函数。
- 临时对象的字段：`mk(1).o?.size`；`mk(1).o == null` 可用。
- 方法体内 `borrow val x = this.o`，非空字段同样；写 `this.o?.size` 或传给函数。
- `Box<S>` 载荷里的 String 作显示或接收者：`"${b.value.a}"`、`b.value.a.length`，与字段无关；把 `b.value` 传给函数可用。
- 两层循环里遍历 Map 时 `return`，非空 Map 同样。
- `f(this)`、`f(rc.value)`、`f(box.value)` 传给 `T?` 形参；具名 `Box<T>` 传给 `Box<T>?` 形参。
- 泛型构造从 `List<T>?` 形参推断 `T`：`G(listOf("a"), 3)` 报 `L0144`，写 `G<String>(…)` 可用。
- 只在一个分支里移走外层所有者报所有权暂缓，归 E2/E3。

## 验收

- `native_cli nullable_owner_fields`（6 例，正例均跑两个原生入口）：七种字段的建值、判空、赋值与析构次序；经借用读取与 `replace`；循环中途离开；可空借用实参；`Box`、`Rc` 的 Elvis；三个负例的诊断码。
- `tagged_nullable_widening_requires_the_exact_payload_and_a_shared_source`：验证器只接受载荷类型完全相同的共享借用扩宽，拒绝其他载荷与独占借用。

## 本地实测

macOS arm64；只选相关用例，其余交给 PR 的 CI。

| 检查 | 结果 |
|---|---|
| `lang-cli --test native_cli nullable_owner_fields` | 6 过，0 败 |
| `lang-cli --test native_cli`：`tested_fields field_containers nullable elvis narrowed value_class safe_ box rc_ container iterate borrow loop_binding map_ replace unsupported construct shared_handle` | 原有用例无失败，2 忽略（原有） |
| `lang-codegen --lib`：`nullable refine_subset elvis field_ recipe runtime verify value_class safe_ argument iteration container_operation when lower_frontend type_plan borrow` | 三条断言旧拒绝的用例改为正向后无失败，19 忽略（原有） |
| 随机程序与独立模型对照输出及析构次序，含五种可空堆字段 | 420 例一致 |
| 70 个程序的 `leaks --atExit` | 0 泄漏 |
| `lang-codegen`、`lang-cli` 的 clippy（`--all-targets -D warnings`） | 通过 |

未跑全量 native 测试与 Linux，留给 PR 的 CI。

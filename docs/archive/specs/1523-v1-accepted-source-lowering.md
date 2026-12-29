# SPEC-1523：前端接受的写法不再以内部错误结束

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对元素作 `when` 主体、元素字段与嵌套容器读取、临时父对象字段，或函数值存储诊断时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | [SPEC-1393](1393-v1-n03-tested-fields.md)、[SPEC-1380](1380-v1-element-field-access.md) |
| 所属 Phase | 3–5 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 10](../../guide/10-ownership-borrowing-drop.md)、[Guide 12](../../guide/12-collections-destructuring.md)；不改语言语义 |

v1 普查 c 类缺口：`kovenc check` 通过，原生生成却报 `InvalidModel`、`MissingFact`，或 `check` 只说 deferred codegen facts 而没有位置。

## 目标与边界

| 写法 | 原因 | 现在 |
|---|---|---|
| `error("${a} ${b} ${c}")` | 拼接消费前一段文本，中止路径却仍传递它 | 支持 |
| `(g()?).n`、`Ok((g()?).n)` | `?` 的结果没有当作临时父对象，读完字段后不析构 | 支持；读完即析构一次 |
| `println(User("a", 1).name)`、`println(find(1)!!.name)` | 临时父对象字段只允许普通 class | 含 String 的值类同样支持 |
| `when (xs[1]) { null -> …; else -> … }` | 元素不能作主体 | Copyable 元素支持 `null`、`is`、等值条件与 `else`；MoveOnly 可空元素支持 `null` 与 `else` |
| `val a: List<Int?>? = listOf<Int?>(1, null)` | 可空容器不接受内联可空元素；`null` 元素取了外层容器的类型 | 支持，元素可为 `Box<P>?`、`String?` 与嵌套列表 |
| `hs[0].m["a"]`、`"a" in hs[0].m`、`hs[0].xs[1]` | 元素字段没有登记就地借用 | 支持，含多级字段；键与下标各求值一次 |
| `g[1].getOrNull(0)`、`g[1][0]`、`g[1].size` | 内层容器被当作要移出的元素 | 支持任意层数，内层只借用 |
| `{ x.value.n }`（非 `move`，`x` 为 Box） | 捕获只有借用，却按所有权绑定读取 | 支持载荷字段、整个 Copyable 载荷与 `when (x.value)` |
| `rc.value.name + (if (b) { return … } else { … })` | 句柄在运算完成前就被清理，提前返回的出口漏掉它 | 句柄保留到运算完成；每个出口各释放一次 |
| 含 String 的值类的 `Int?`、`Unit?`、Copyable 值类 `?` 字段 | 只允许 Copyable 值类 | 支持读到局部、返回与 `this.f` |
| `borrow val q = b.xs` 后写 `b.n`、`b.p`，或 `b.ys.add(…)` | 借用覆盖整个对象，与兄弟字段的独占借用冲突 | 只借所需字段；来源可为多级字段，写被借字段自身仍报 L0135 |

- 判定元素只在读标记期间借用它，读完即归还，之后才进入分支；元素留在容器里。
- 临时容器的元素作主体时，容器在标记读出后、进入分支前析构。

### 改为结构化诊断

- 函数值存入 List、Map、class、值类或枚举载荷属 [ADR-0034](../../adr/accepted/0034-refine-closures-and-callable-views.md) 延后项：
  在存入处报 L0145，不再显示内部错误；
  同一函数类型在 `Result` 中混用两种闭包布局时同样处理。不新增能力，也不新增诊断码。
- 临时容器的元素字段（`mk()[0].n`、`mk()[0].m["a"]`）与元素字段里的 MoveOnly 内层元素（`hs[0].names[0]`、`.length`）
  报带位置的 L0164。

### 仍不支持的形状

以下仍报 `UnsupportedNode` 或所列诊断：

- 临时父对象字段的 `.clone()`、`.size`、下标、`for`、`in`，以及借给 `String?` 形参（`len(C("a").name)`、`1 in make().xs`）。
- Elvis 结果的字段参与 `+`、比较或再接 Elvis：`(find(1) ?: d).name + "x"`。
- 元素是 Map：`ms[0].size`、`ms[0].contains(k)`；`ms[0][k]` 仍报 L0136。
- 普通 class 的可空容器字段 `val xs: List<Int>?`。
- 借着 `b.i.a` 时写 `b.i.k`（同一内层对象的兄弟字段）；方法内 `borrow val q = this.xs`。
- `Box` 载荷里的 MoveOnly 字段：`box.value.name`。
- 闭包调用结果直接取字段：`f().n`。
- 写入元素字段里的元素 `hs[0].xs[0] = 1`，以及 `for (x in mk()[0].xs)`：`check` 仍只报 deferred codegen facts。
- `mk()[0].getOrNull(0)`（临时外层容器）报 L0164。

## 验收

- `native_cli accepted_source_lowering`（14 例）：正例均跑单文件与项目两个入口，用 `deinit` 输出核对析构次序；
  负例核对 L0164、L0145、L0135。
- 相关 `native_cli` 过滤 948 项：首轮 939 通过、6 忽略、3 失败；失败为两个新用例的样例错误和一个断言旧诊断文本的用例，
  修正后复跑 `recursive_storage accepted_source result_function_payload` 26 项通过、4 忽略。
- `lang-frontend` 全部测试目标：首轮五个目标中有六个用例断言旧的暂缓边界，改用仍暂缓的写法或 L0164 后，这五个目标全部通过；
  其余目标首轮即通过。
- `lang-codegen --lib` 相关过滤：首轮 3268 通过、35 忽略、6 失败；六例都断言已放开的旧限制，改为断言新行为后定向复跑通过。
- `project_cli` 相关过滤 71 项通过、2 忽略；三个 crate 的 clippy 无警告。
- `leaks --atExit` 抽样 21 个程序（与 SPEC-1524 合计）均 0 泄漏。
- 只在 macOS arm64 实测；Linux 交给 PR 的 CI。

## 后续更新

2026-12-29，开 PR 前的独立复核发现三处内部错误，均已改正；不改语言语义。

**下标改写接收者。** Guide 12 规定下标读取先求值接收者、再求值下标。`g[0][i]`、`h.xs[i]`、`hs[0].xs[i]` 的接收者是投影，
求值后已指向具体存储，下标若改写它或它的上级，元素地址就失效。此前前端在下标之后才检查一次读取，因此放行，原生生成报 `InvalidModel`。
现在报 `L0135`，主位置是改写处，标签指向接收者。

- 收窄后的枚举载荷 `e.xs[if (b) { e = E.Z; 0 } else { 0 }]` 此前没有被任何阶段拦下，运行时读到已释放的内存；同样改报 `L0135`。
- 冲突只在下标正常完成时成立；改写后随即 `return`、`break` 的路径照常通过。
- 下标读取同一容器（`g[0][g[0].size - 1]`、`h.xs[h.n]`）、改写其他对象或兄弟字段都合法。后者此前也报 `InvalidModel`，现可执行。
- 直接写出的局部容器 `xs[i]` 在下标完成后才取得元素地址，边界检查看到改写后的长度，行为不变。
- `h.xs[i] = v` 仍按 Guide 12 的替换顺序，下标可以改写同一容器。
- 影子内核没有“下标完成时才冲突”的操作：下标改写投影接收者的根时，投影退回范围外，不静默接受。
  `h.xs[take(h)].ys[0]` 这类末级元素读取改为在取值点复核所属根，与前端同报 `L0131`。
- 元素字段按整个元素比较：`hs[0].xs[{ hs[0].n = 1; 0 }]` 报 `L0135`，与既有的元素字段借用粒度一致。

**按下标写兄弟容器字段。** 借着或遍历 `b.xs` 时，`b.ys[0] = v`、`b.ys[0].f = v` 及其复合赋值现可执行。
校验器此前只认 `inout` 形参与 `this` 的字段能提供独占元素，现在也认自有对象的直接字段；元素沿用容器所在的字段来证明与兄弟字段不相交。

**借用结果的来源字段。** `borrow val q = b.xs.first()`、`b.m.requireValue(k)` 后写兄弟字段现可执行：来源只借该字段，借用结果沿用来源的路径。
写来源字段自身、替换整个对象仍报 `L0135`。

**`inout List` 按下标读取。** 准入此前要求元素可写，`List` 形参的 `xs[0]` 因此报 `UnsupportedNode`，借用元素则报 `InvalidModel`。
现在下标求值完成后，从独占借用取一次短暂的共享再借用来读元素，读完归还。校验器仍不允许经独占借用直接形成 `List` 元素位置。

**判等合同与 L0145 位置。** `StructuralEqual` 的校验现在递归检查元素类型，普通 class、`Rc`、Map、函数值等没有判等的成员在 SSA 校验处拒绝，
不再推迟到 LLVM。函数值字段的布局失败只指向向该字段存入函数值的构造；找不到时留在字段声明处，不指向其他文件里的无关构造。

仍报 `UnsupportedNode`：

- 来源根经判空收窄后借它的字段，再写兄弟字段：`if (b != null) { borrow val q = b.xs; b.n = 4 }`。
- `swap(&b.ys, &b.i.a)`，无论是否借着 `b.xs`。
- 下标求值期间写另一个元素的字段：`hs[0].xs[{ hs[1].n = 1; 0 }]`。
- 多级字段来源的 `borrow val q = b.i.a.first()` 自身；借着 `b.i.m.requireValue(k)` 时写同一内层对象的 `b.i.k`。
- 值类的容器字段作来源时写兄弟字段。

- `println(xs[if (b) return 9 else 0])`：`println` 实参的下标里提前返回，与容器种类和借用方式无关；先绑定局部即可。

验收见 `native_cli accepted_source_lowering`（新增 4 例）、`survey_repairs`、`project_cli function_storage`、`lang-frontend ownership_index_receiver`（4 例）与校验器单元用例。

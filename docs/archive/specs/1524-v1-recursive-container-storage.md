# SPEC-1524：枚举、值类与普通 class 经容器递归

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对递归类型的布局登记、析构深度或容器元素准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | [SPEC-1397](1397-v1-container-equality.md) |
| 所属 Phase | 4–5 |
| 路线图 | [L1](../../roadmap/by-stage.md) |
| 规范 | [Guide 08](../../guide/08-class-family-members.md)、[Guide 11](../../guide/11-copyability-layout-construction.md)、[Guide 12](../../guide/12-collections-destructuring.md)；不改语言语义 |

## 规则依据

Guide 08 要求内联递归经普通 class、Box、动态顺序容器或其他固定大小的间接 handle 打断；Guide 11 的有限内联布局图
把动态顺序容器列为固定大小 handle。Guide 12 定义 Map 为独占的 owning 容器，header 大小不随条目变化，
因此按“其他固定大小间接 handle”处理。Guide 没有逐字列出 Map；前端原本就接受这种声明，不报 L0116。

## 目标与边界

- `enum class Json { Null, Num(v: Int), Items(items: List<Json>), Obj(m: Map<String, Json>) }` 可建值、用 `when` 读取、
  借用遍历、判等、整体移动、移出或替换元素并析构。
- 递归点可在 `List`、`MutableList`、`Array`、`Map`、`MutableMap` 之后，也可再经过值类、`List<E?>`、`List<E>?` 或 `Map<K, E>?`。
- 普通 class（含泛型与互相递归的 class）经容器递归：读 `t.kids.size`、`t.kids[0].name`、`for (k in t.kids)`。

### 实现

- 类型登记再次到达正在布局的枚举或值类时，先声明一个 MoveOnly 身份供容器引用，成员齐全后补上定义。
  没有递归的程序类型编号不变。
- 目标布局按需计算成员；容器只占 handle，元素步长与 Map 槽位在全部布局就绪后核对。真正的内联环仍被拒绝。
- 析构沿用逐类型的 drop glue，次序不变：先执行 `deinit`，字段与元素逆序。

### 析构深度

析构是递归调用，深度受调用栈限制。8 MB 主线程栈、未优化目标、每层一个元素时实测：

| 形状 | 完成 | 溢出 |
|---|---|---|
| 枚举经 `List` | 57,812 层 | 58,515 层 |
| class 经 `List` | 73,984 层 | 74,687 层 |
| 枚举经 `Map` | 39,531 层 | 40,234 层 |
| 对照：原已支持的 `class N(val next: N?)` | 104,394 层 | 105,273 层 |

超过上限时进程以信号结束。Guide 没有规定析构深度；改为迭代析构需要另立 Spec。子线程栈较小，未实测。

### 仍不支持的形状

- 一个分支移走枚举载荷、另一分支在作用域末析构资源载荷：`check` 报 deferred codegen facts。非递归枚举同样如此，
  属 E2/E3 条件析构。
- 函数值作递归载荷（ADR-0034）。
- [SPEC-1523](1523-v1-accepted-source-lowering.md) 与 SPEC-1397 列出的元素字段、临时父对象和 Map 元素限制同样适用于递归类型。

## 验收

- `native_cli recursive_storage`（7 例）：单文件与项目两个入口，覆盖上述各形状、析构次序与一万层嵌套。
- 前端、代码生成、项目入口与 clippy 的结果与 SPEC-1523 同批执行，见其验收节。
- `leaks --atExit`：枚举、class 树、泛型与互递归、移出与替换共 6 个程序 0 泄漏。
- 只在 macOS arm64 实测；Linux 交给 PR 的 CI。

## 后续更新

2026-12-29，修正一处遗漏：值为枚举或值类、且布局里出现自身可空形式（`enum class W { N, C(f: List<W?>) }`）时，
`MutableMap<K, W>.remove` 报 `InvalidModel`。登记 `W` 会先经 `List<W?>` 把 `W?` 记成普通内联可空布局，随后与 Map 结果布局冲突。
现在先声明全部 Map 结果类型，再登记布局，任何位置先到达 `W?` 都得到同一种布局；没有 Map 查询或 `remove` 的程序不受影响。

仍不支持：

- 泛型枚举经容器递归（`enum class T<E> { Leaf(v: E), Node(kids: List<T<E>>) }`）报 `UnsupportedNode`。
- 值类型 `W` 为带自有载荷的枚举时，程序只要有 `MutableMap<K, W>.remove`，对 `W?` 形参、循环元素或下标元素的
  `when (x) { null -> … }` 就报 `InvalidModel`，与是否递归无关；`if (x == null)` 与具名局部不受影响。`W?` 在一个程序里
  只登记一种布局，`remove` 使它成为 Map 结果布局，而这些 `when` 按普通可空布局生成。形参与循环元素两种早于本批，
  下标元素由 `UnsupportedNode` 变为 `InvalidModel`。绕行写法见[已知限制](../../tutorials/known-limitations.md)。

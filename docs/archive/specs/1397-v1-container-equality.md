# SPEC-1397：顺序容器与 Box 判等

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `List`、`Array`、`MutableList`、`Box` 或 MoveOnly 字段的 `==` 时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `5fb316e3d` |
| 所属 Phase | 2、3、4 |
| 路线图 | [L1](../../roadmap/by-stage.md) |
| 前置 | [SPEC-1390](1390-v1-enum-equality-layouts.md) |
| 规范 | [Guide 03 值语义能力](../../guide/03-types-generics.md#值语义能力)、[Guide 12](../../guide/12-collections-destructuring.md)；不改语言语义 |

Guide 03 的能力表已规定这些类型在元素满足时可判等。此前直接比较报 `UnsupportedNode` 或 `MissingFact`，经 `Equatable` 上界报 L0161。

## 目标与边界

- `Array<T>`、`List<T>`、`MutableList<T>`：长度不同立即不等，否则按索引升序比较到第一个不等的元素。`Box<T>` 比较内部值。
- 可用位置：`==` 与 `!=`、`<T : Equatable>`、`contains`、`indexOf`、`in`，以及作为 value class 字段、枚举载荷、可空值或另一容器的元素。
- 元素可以是能力表中任何满足 `Equatable` 的类型，含可空元素与嵌套容器。浮点元素按 IEEE 754，没有同一对象即相等的捷径：含 `NaN` 的列表不等于自身。
- 两侧只借用：先左后右各求值一次，具名值保持可用，临时值在比较后或右侧提前退出时释放一次。
- `T?` 与 `T` 混合比较扩到所有按借用比较的类型，含 MoveOnly 值类与枚举（普查 L1 第 5 行的比较部分）。
- MoveOnly 字段就地比较：`this.m == o.m`，`m` 可为含 String 的值类、枚举、容器或其可空形式（普查 L1 第 2 行）。
- 元素确定不可判等时仍报 L0085（直接比较）或 L0161（上界）。准入沿 `Box` 与容器传到元素，递归声明中交换形参也会检查到。`Hashable` 与 Map 键准入不变。

元素比较按存储类型各生成一个内部函数，与 Map 键判等共用同一套规则；嵌套与递归类型互相调用，不在每个比较处展开。

### 仍不支持的形状

前三项在基线上不做比较也失败，与判等无关；第四项是比较操作数的缺口。本片均未改：

- 可空元素容器的可空形式：`val a: List<Int?>? = listOf<Int?>(1, null)` 报 `UnsupportedNode`；元素为 `Box<P>?` 时报 `InvalidModel`。
- 经容器递归的类型：`enum class Json { Null, Items(items: List<Json>) }` 建值即报 `UnsupportedNode`；经 `Box` 递归可用。
- `Box<T>` 只能装具体的 value class 或 enum class，`Box<Int>`、`Box<List<Int>>` 仍报 L0117。
- `Rc<M>` 的 `value` 整值作 MoveOnly 比较操作数：`h.m == h.r.value` 报 `UnsupportedNode`。

## 验收

- 实现前：封闭矩阵中的直接比较在基线报 `UnsupportedNode` 或 `InvalidModel`，经上界的比较报 L0161。
- 封闭矩阵：三种容器 × 22 种元素 × 各使用位置，连同浮点、递归、Box、求值次序、MoveOnly 字段与诊断，`native_cli` 过滤 `container_equality equality map_keys sequential_membership` 147 项通过。
- 随机对照：40 个种子 × 60 对嵌套值，每对核对 `==`、`!=` 与上界比较，与独立模型一致；提交的默认值为 2 个种子。生成器跳过上节第一项形状。
- 释放：分配计数测试证明具名值、临时值与提前退出各释放一次；`leaks --atExit` 抽样 0 泄漏。
- 共享：`List<Row>` 与 `List<Int>` 各只生成一个判等函数。
- `lang-codegen --lib` 过滤 `equality map_key structural` 80 项、`render verify ownership` 208 项通过；`lang-frontend` 全部测试目标 4965 项通过、23 项忽略；三个 crate 的 clippy 无警告。
- 只在 macOS arm64 实测；Linux 交给 PR 的 CI。

## 后续更新（2026-12-29）

独立复核发现 `Box<T>?` 直接判等报 `InvalidModel`，“可空值”一项当时没有覆盖到它。原因是 SSA 校验只允许可空的普通 class 与 `Rc` 借用做判空分流，漏了 `Box`；经容器元素的比较走另一条路径，因此正常。现已接通两侧可空、`Box<T>?` 与 `Box<T>` 混合、值类字段、递归枚举载荷 `Node(l: Box<T>?, n: Int)` 与 `Equatable` 上界。

`Rc<T>?` 与普通可空 class 不是同类问题：Guide 03 能力表规定两者不可判等，继续报 L0085。

仍不支持的相邻写法，均与比较本身无关：

- `mk(1) ?: return`、`mk(1) ?: Box(…)`，左侧载荷为 `Box<T>`：Elvis 不接纳 `Box` 载荷，报 `UnsupportedNode`。
- 普通 class 的 `Box<T>?` 字段，见 [SPEC-1394](1394-v1-n03-nullable-value-class.md) 的后续更新。

验收：`nullable_boxes_compare_their_payload`（两个原生入口）与 `nullable_shared_and_class_owners_stay_incomparable`。

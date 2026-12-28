# 只读集合算法

> **性质**：实现事实 · **状态**：current · **读取时机**：修改 `koven.algorithms` 只读集合算法或其标准源授权时 · **唯一真源**：`lang-std` 源码、CLI 宿主与测试

[SPEC-0980](../archive/specs/0980-collection-algorithms-batch-a.md) 的四类 receiver 都有
`map`、`fold`、`contains`、`indexOf`。`transforms.ko` 只取得可信扩展身份。
[View.map](../archive/specs/1050-view-map-initializer.md) 位于已获范围下标权限的 `ranges.ko`，
直接借用 `this[index]`。导入规则不变，普通源码不能依此存储视图；
视图下标对普通源码按元素类别开放：Copyable 元素与 `List` 一样在值语境取得副本（[SPEC-1336](../specs/active/1336-view-copyable-index.md)），
MoveOnly 元素只在比较、`+` 与插值中就地借用（[SPEC-1333](../archive/specs/1333-moveonly-element-reads.md)）。
闭包捕获具名 `View` 形参或 `borrow val` 视图时，检查阶段报 L0164。

- `fold`、`contains`、`indexOf` 把 receiver 作为 Borrow 实参转交私有顶层函数。`contains` 检查 `indexOf` 的结果是否非负。
- 可信扩展的 receiver 模板参与 lambda 结果类型补解。`map` 通过同步列表初始化器按升序调用回调，
  对非零起点使用视图相对下标。源元素保持共享借用，回调返回的新元素归结果列表所有。
  对 [List、视图](../archive/specs/1109-synchronous-list-callback-captures.md)及 [Array、MutableList](../archive/specs/1113-array-mutable-list-map-captures.md)，内联回调可共享借用[任意输入元素](../archive/specs/1117-non-scalar-input-synchronous-map-captures.md)（含 `String`、MoveOnly `class`、`value class` 与[全部 12 种非 Unit 标量基元](../archive/specs/1136-scalar-synchronous-map-captures.md)），独占借用局部标量（支持直接赋值、[整数复合赋值](../archive/specs/1135-inout-and-callback-compound-assignment.md)与[浮点复合赋值](../archive/specs/1116-floating-inout-and-callback-compound-assignment.md)）并返回任意标量基元。
  空输入不调用回调，调用结束时写回各自的局部变量。
  Unit 输入仍逐项求值和检查下标。普通读取不加载载荷，传给同步回调时复用元素位置及共享借用，
  回调显式返回 Unit 时先求值再清理，只退出当前回调。传到 Unit? 形参或写入 Unit? 局部时仍构造存在位。
  `if` 和 `when` 汇合为 Unit? 时源于正常分支的实际尾表达式，缺少来源时报告 UnsupportedNode。
  见 [Unit 元素与调用](../archive/specs/1062-v1-unit-map-input.md)。
- [可空 Unit 写入](../archive/specs/1072-v1-nullable-unit-element-writes.md)与集合构造共用元素求值。
  下标替换、追加或指定位置插入前，正常返回的 Unit 先形成可存储的值，再按目标类型包装存在位。
  替换与插入先保留下标值，右侧计算后才按当前大小检查边界。提前退出沿原路径清理，不构造新元素。
- 验证器按 SSA 实际用途检查初始化闭包的两个共享捕获、唯一同步调用和环境的使用范围。
  只有通过检查的范围引用和闭包槽位可用。转发、逃逸、复用环境、复用引用和 owned 捕获仍被拒绝。
  旧 F6 的通用槽位禁用证明未覆盖此例外，直接证据为 [SSA 正反例](../../crates/lang-codegen/src/ssa/range_lowering_tests/view_initializer.rs)。
- 修改外部计数器的回调仍有[原生限制](../tutorials/known-limitations.md)。

## 顺序容器包含性

`x in c` / `x !in c`（[SPEC-0973](../archive/specs/0973-sequential-container-membership.md)，Guide 12 v0.92）不经名字解析：
右操作数为 Array/List/MutableList/View 时，类型阶段在可信扩展来源中按 receiver 构造器选出私有顶层
`containsElement(source, element)`，把二元节点登记为普通调用描述符，实参按源码顺序 `[left, right]`
映射到 `(element, source)` 槽位，先左后右沿用具名实参乱序的既有求值路径。`UnitCallDescriptor::source_arguments`
统一给出实参；所有权合同收集、调用检查、drop 规划（同 Map 中缀，析构点在 CallReturn）、refine 与兼容 lowering
都以左右操作数作两个实参复用普通调用路径（无 callee），`!in` 在调用结果上取反；
不新增 SSA 操作。宿主未加载可信标准源时不登记调用，后端缺调用事实时结构化失败。

subjectful `when` 的 `in c` / `!in c`（[SPEC-0981](../archive/specs/0981-when-sequential-container-in.md)）选用同一组私有函数，
但不登记普通调用：主体没有对应的实参表达式，`c` 自身又常是调用。类型阶段按 `(when, entry, alternative)` 登记
`UnitSequentialWhenMembershipDescriptor`，后端按「调用方实例 + `c`」规划比较函数实例。与 Map 条件共用
`WhenComparisonCompleted` 清理点：临时容器在判定后、进入分支体或尝试下一条件之前析构。

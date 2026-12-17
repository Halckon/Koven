# 只读集合算法

> **性质**：实现事实 · **状态**：current · **读取时机**：修改 `koven.algorithms` 只读集合算法或其标准源授权时 · **唯一真源**：`lang-std` 源码、CLI 宿主与测试

`lang-std/koven/algorithms/transforms.ko`（[SPEC-0980](../archive/specs/0980-collection-algorithms-batch-a.md)）在
Array/List/MutableList/View 上各声明 `map`、`fold`、`contains`、`indexOf` 可信扩展。CLI 宿主把它追加在全部常驻标准源之后，
既有 descriptor 位置不变，只授予范围扩展身份（即可信扩展来源），不授予范围 producer 或文本原语。

- fold/contains/indexOf 把 receiver 作普通 Borrow 实参转发给私有顶层 helper 迭代：native 尚不接受以扩展 receiver
  `this` 作 `for` 源。contains 复用 indexOf 的 helper（`>= 0`）。
- View 没有索引读取原语，`View.map` 在初始化闭包里以同包 `drop` 取得子视图的首元素。
- 可信扩展的 receiver 模板也参与 lambda 结果补解第二段的部分解（与第一段同源），`map` 的 `R` 由此得出。
- native：fold/contains/indexOf 四种 receiver 已运行。`map` 的初始化闭包须捕获函数形参 `transform`，而
  [捕获 Fn 的环境尚无 concrete ABI](callable-instance-plans.md)；泛型被调方的可变捕获回调也无 ABI；
  两者都在 build 时结构化报 UnsupportedNode，见[已知限制](../tutorials/known-limitations.md)。

## 顺序容器包含性

`x in c` / `x !in c`（[SPEC-0973](../archive/specs/0973-sequential-container-membership.md)，Guide 12 v0.92）不经名字解析：
右操作数为 Array/List/MutableList/View 时，类型阶段在可信扩展来源中按 receiver 构造器选出私有顶层
`containsElement(source, element)`，把二元节点登记为普通调用描述符，实参按源码顺序 `[left, right]`
映射到 `(element, source)` 槽位，先左后右沿用具名实参乱序的既有求值路径。`UnitCallDescriptor::source_arguments`
统一给出实参；所有权合同收集、调用检查、drop 规划（同 Map 中缀，析构点在 CallReturn）、refine 与兼容 lowering
都以左右操作数作两个实参复用普通调用路径（无 callee），`!in` 在调用结果上取反；
不新增 SSA 操作。宿主未加载可信标准源时不登记调用，后端缺调用事实时结构化失败。

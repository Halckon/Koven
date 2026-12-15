# 只读集合算法

> **性质**：实现事实 · **状态**：current · **读取时机**：修改 `koven.algorithms` 只读集合算法或其标准源授权时 · **唯一真源**：`lang-std` 源码、CLI 宿主与测试

`lang-std/koven/algorithms/transforms.ko`（[SPEC-0971](../specs/active/0971-collection-algorithms-batch-a.md)）在
Array/List/MutableList/View 上各声明 `map`、`fold`、`contains`、`indexOf` 可信扩展。CLI 宿主把它追加在全部常驻标准源之后，
既有 descriptor 位置不变，只授予范围扩展身份（即可信扩展来源），不授予范围 producer 或文本原语。

- fold/contains/indexOf 把 receiver 作普通 Borrow 实参转发给私有顶层 helper 迭代：native 尚不接受以扩展 receiver
  `this` 作 `for` 源。contains 复用 indexOf 的 helper（`>= 0`）。
- View 没有索引读取原语，`View.map` 在初始化闭包里以同包 `drop` 取得子视图的首元素。
- 可信扩展的 receiver 模板也参与 lambda 结果补解第二段的部分解（与第一段同源），`map` 的 `R` 由此得出。
- native：fold/contains/indexOf 四种 receiver 已运行。`map` 的初始化闭包须捕获函数形参 `transform`，而
  [捕获 Fn 的环境尚无 concrete ABI](callable-instance-plans.md)；泛型被调方的可变捕获回调也无 ABI；
  两者都在 build 时结构化报 UnsupportedNode，见[已知限制](../tutorials/known-limitations.md)。

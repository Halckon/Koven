# 已知限制

> **性质**：教程辅助页 · **状态**：current · **读取时机**：程序通过 `kovenc check` 却在 `kovenc build`／`run` 失败时 · **唯一真源**：本页与 `known-limitations.json`

下列程序都符合[现行 Guide](../guide/README.md)，`kovenc check` 通过，但当前原生后端还不能编译，
`kovenc build`／`run` 以退出码 2 失败。每条给出可运行的绕行写法。`scripts/check_known_limitations.py`
逐条实测：限制不再复现或绕行写法输出不符时检查失败，本页随之删改，不会过期。

## 非空 `mapOf(...)` / `mutableMapOf(...)`

已解除：带实参的 `mapOf("a" to 1, ...)`／`mutableMapOf(...)` 在普通函数和泛型函数里都能原生构建运行
（见 [SPEC-0968](../archive/specs/0968-non-empty-map-of.md)）。本节只保留供旧链接定位，不再有限制条目。

## `View` 上的 `koven.algorithms` 的 `map`

`List`／`Array`／`MutableList` 上的 `xs.map { ... }` 已能原生运行；`View` receiver 的标准库实现要把视图 `this`
捕获进 `List(size) { ... }` 的初始化闭包，而原生后端不允许把视图存进闭包环境，构建以 `UnsupportedNode` 失败。

```koven limit-collection-map
import koven.algorithms.*
fun main() { val xs = listOf(1, 2, 3); val ys = xs.drop(1).map { it * 2 }; println("${ys[1]}") }
```

绕行：直接用 `List(size) { index -> ... }` 按索引构造。

```koven fix-collection-map
fun main() { val xs = listOf(1, 2, 3); val ys = List<Int>(xs.size - 1) { index -> xs[index + 1] * 2 }; println("${ys[1]}") }
```

## 循环体内的借用局部

已解除：Guide v0.95 启用的循环体内借用局部（R-loop）已接入所有权细化层原生构建运行
（见 [SPEC-1022](../archive/specs/1022-e3-loop-borrow-locals-native.md)）。本节只保留供旧链接定位，不再有限制条目。

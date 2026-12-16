# 已知限制

> **性质**：教程辅助页 · **状态**：current · **读取时机**：程序通过 `kovenc check` 却在 `kovenc build`／`run` 失败时 · **唯一真源**：本页与 `known-limitations.json`

下列程序都符合[现行 Guide](../guide/README.md)，`kovenc check` 通过，但当前原生后端还不能编译，
`kovenc build`／`run` 以退出码 2 失败。每条给出可运行的绕行写法。`scripts/check_known_limitations.py`
逐条实测：限制不再复现或绕行写法输出不符时检查失败，本页随之删改，不会过期。

## 非空 `mapOf(...)` / `mutableMapOf(...)`

带实参的 `mapOf("a" to 1, ...)` 在普通函数里已能原生构建；但写在泛型函数里（`K`、`V` 是类型形参）时，原生后端
还不能为泛型 Map 实例生成代码（空 `mapOf<K, V>()` 同样如此），构建以 `UnsupportedNode` 失败。

```koven limit-non-empty-map-of
fun <K : Hashable, V> single(own k: K, own v: V): Map<K, V> { return mapOf(k to v) }
fun main() { val m = single("a", 1); println("${m.size}") }
```

绕行：在用到具体类型的非泛型函数里直接构造。

```koven fix-non-empty-map-of
fun single(own k: String, own v: Int): Map<String, Int> { return mapOf(k to v) }
fun main() { val m = single("a", 1); println("${m.size}") }
```

## `koven.algorithms` 的 `map`

`xs.map { ... }`（四种 receiver）符合 Guide v0.91，但其标准库实现要在 `List(size) { ... }` 的初始化闭包里调用
`transform`，原生后端还没有“闭包捕获函数值”的 ABI，构建以 `UnsupportedNode` 失败。

```koven limit-collection-map
import koven.algorithms.map
fun main() { val xs = listOf(1, 2, 3); val ys = xs.map { it * 2 }; println("${ys[2]}") }
```

绕行：直接用 `List(size) { index -> ... }` 按索引构造。

```koven fix-collection-map
fun main() { val xs = listOf(1, 2, 3); val ys = List<Int>(xs.size) { index -> xs[index] * 2 }; println("${ys[2]}") }
```

## 向 `koven.algorithms` 回调传可变捕获闭包

修改外层局部 `var` 的回调（如在 `fold` 回调里计数）符合 Guide v0.91，但原生后端只为非泛型被调方提供可变捕获
ABI，集合算法都是泛型扩展，构建以 `UnsupportedNode` 失败。

```koven limit-collection-mutating-callback
import koven.algorithms.fold
fun main() { var calls = 0; val total = listOf(1, 2).fold(0) { acc, x -> calls = calls + 1; acc + x }; println("${total} ${calls}") }
```

绕行：先把容器绑定到局部 `val`，再改用 `for` 循环。

```koven fix-collection-mutating-callback
fun main() { val xs = listOf(1, 2); var calls = 0; var total = 0; for (x in xs) { calls = calls + 1; total = total + x }; println("${total} ${calls}") }
```

## `Map`/`MutableMap` 上的 `koven.algorithms` 成员

`isEmpty`、`isNotEmpty`、`forEach`、`containsKey` 对 `Map`/`MutableMap` receiver 符合 Guide v0.91、
`kovenc check` 通过，但它们是泛型 `Map<K, V>` 形参的函数，原生后端尚不能降级泛型 Map 形参，构建以
`UnsupportedNode` 失败。

```koven limit-map-algorithms
import koven.algorithms.*
fun main() { var m = mutableMapOf<String, Int>(); m.put("a", 1); m.forEach { k, v -> println(k) } }
```

绕行：直接用内建 `size`、`contains` 与 `for ((key, value) in map)`。

```koven fix-map-algorithms
fun main() { var m = mutableMapOf<String, Int>(); m.put("a", 1); for ((k, v) in m) { println(k) } }
```

## 把 mutating closure 交给泛型函数

修改捕获的局部 `var` 的闭包（mutating closure）交给泛型函数（含 `koven.algorithms` 的 `forEach` 等成员）时，
原生后端尚不能降级，构建以 `UnsupportedNode` 失败；同样的闭包交给非泛型函数可以运行。

```koven limit-generic-mutating-closure
import koven.algorithms.*
fun main() { var sum = 0; listOf(1, 2, 3).forEach { x -> sum = sum + x }; println("${sum}") }
```

绕行：在普通 `for` 循环里直接累加。

```koven fix-generic-mutating-closure
fun main() { var sum = 0; val xs = listOf(1, 2, 3); for (x in xs) { sum += x }; println("${sum}") }
```

## 内层 lambda 捕获外层 lambda 的形参

回调里再写一个捕获外层回调形参的 lambda（例如在 `forEach` 回调内调用 `count { y -> y <= x }`）时，
原生后端尚不能降级，构建以 `UnsupportedNode` 失败。

```koven limit-nested-capturing-lambda
import koven.algorithms.*
fun main() { val xs = listOf(1, 2); xs.forEach { x -> println("${xs.count { y -> y <= x }}") } }
```

绕行：外层改用 `for` 循环，只保留一层 lambda。

```koven fix-nested-capturing-lambda
import koven.algorithms.*
fun main() { val xs = listOf(1, 2); for (x in xs) { println("${xs.count { y -> y <= x }}") } }
```

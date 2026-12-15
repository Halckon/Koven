# 已知限制

> **性质**：教程辅助页 · **状态**：current · **读取时机**：程序通过 `kovenc check` 却在 `kovenc build`／`run` 失败时 · **唯一真源**：本页与 `known-limitations.json`

下列程序都符合[现行 Guide](../guide/README.md)，`kovenc check` 通过，但当前原生后端还不能编译，
`kovenc build`／`run` 以退出码 2 失败。每条给出可运行的绕行写法。`scripts/check_known_limitations.py`
逐条实测：限制不再复现或绕行写法输出不符时检查失败，本页随之删改，不会过期。

## 直接对标准库调用使用 `?`

对 `File.readText(...)`、`stdin.readLine(...)` 等标准库调用的结果直接写后缀 `?` 无法原生编译。

```koven limit-try-on-library-call
import koven.io.File
import koven.io.IoError
fun done(): Unit {}
fun show(): Result<Unit, IoError> { val text = File.readText("/nonexistent/x", 64)?; println(text); return Ok(done()) }
fun main() { val r = show(); when (r) { is Ok -> println("ok"); is Err -> println("err") } }
```

绕行：用普通函数原样返回库调用结果，再对该函数调用使用 `?`。

```koven fix-try-on-library-call
import koven.io.File
import koven.io.IoError
fun done(): Unit {}
fun load(path: String): Result<String, IoError> = File.readText(path, 64)
fun show(): Result<Unit, IoError> { val text = load("/nonexistent/x")?; println(text); return Ok(done()) }
fun main() { val r = show(); when (r) { is Ok -> println("ok"); is Err -> println("err") } }
```

## Elvis 作为调用实参

`?:` 表达式直接作为函数实参无法原生编译。

```koven limit-elvis-call-argument
fun find(k: Int): String? { if (k == 0) { return null }; return "found" }
fun main() { println(find(0) ?: "missing") }
```

绕行：先绑定到局部 `val`。

```koven fix-elvis-call-argument
fun find(k: Int): String? { if (k == 0) { return null }; return "found" }
fun main() { val s = find(0) ?: "missing"; println(s) }
```

## 在分支内直接判空 `Result<String?, E>` 的载荷

`is Ok` 分支里直接写 `r.success == null` 时后端报内部模型错误（`InvalidModel`／`MissingFact`）。
同样写法对 `Int?` 载荷可以运行。

```koven limit-nullable-string-payload-test
class Err1(val msg: String)
fun line(k: Int): Result<String?, Err1> { if (k == 0) { return Ok(null) }; return Ok("x") }
fun main() { val l = line(0); when (l) { is Ok -> { if (l.success == null) { println("eof") } else { println("line") } }; is Err -> println("err") } }
```

绕行：先把载荷绑定到局部 `val` 再判空。

```koven fix-nullable-string-payload-test
class Err1(val msg: String)
fun line(k: Int): Result<String?, Err1> { if (k == 0) { return Ok(null) }; return Ok("x") }
fun main() { val l = line(0); when (l) { is Ok -> { val s = l.success; if (s == null) { println("eof") } else { println(s) } }; is Err -> println("err") } }
```

## 非空 `mapOf(...)` / `mutableMapOf(...)`

带实参的 `mapOf("a" to 1, ...)` 符合 Guide v0.86，但原生后端还不能把 `Pair` 拆成键值逐个插入，构建以 `UnsupportedNode` 失败。

```koven limit-non-empty-map-of
fun main() { val m = mapOf("a" to 1, "b" to 2); println("${m.size}") }
```

绕行：从空 `mutableMapOf` 开始逐个 `put`。

```koven fix-non-empty-map-of
fun main() { var m = mutableMapOf<String, Int>(); m.put("a", 1); m.put("b", 2); println("${m.size}") }
```

## `koven.algorithms` 的 `map`

`xs.map { ... }`（四种 receiver）符合 Guide v0.87，但其标准库实现要在 `List(size) { ... }` 的初始化闭包里调用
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

修改外层局部 `var` 的回调（如在 `fold` 回调里计数）符合 Guide v0.87，但原生后端只为非泛型被调方提供可变捕获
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

`isEmpty`、`isNotEmpty`、`forEach`、`containsKey` 对 `Map`/`MutableMap` receiver 符合 Guide v0.87、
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

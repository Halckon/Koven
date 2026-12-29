# 已知限制

> **性质**：教程辅助页 · **状态**：current · **读取时机**：程序通过 `kovenc check` 却在 `kovenc build`／`run` 失败时 · **唯一真源**：本页与 `known-limitations.json`

下列程序都符合[现行 Guide](../guide/README.md)，`kovenc check` 通过，但当前原生后端还不能编译，
`kovenc build`／`run` 以退出码 2 失败。每条给出可运行的绕行写法。`scripts/check_known_limitations.py`
逐条实测：限制不再复现或绕行写法输出不符时检查失败，本页随之删改，不会过期。

## 可空值

### `if`／`when` 作值时移出已收窄的可空所有者

```koven limit-when-moves-narrowed-owner
fun nm(k: Int): String? = if (k == 0) null else "n${k}"
fun main(): Unit { val x = nm(1)
    val r = if (x != null) x else "none"
    println(r) }
```

绕行：

```koven fix-when-moves-narrowed-owner
fun nm(k: Int): String? = if (k == 0) null else "n${k}"
fun main(): Unit { val x = nm(1)
    val r = x ?: "none"
    println(r) }
```

### Elvis 右侧移走外层局部

```koven limit-elvis-moves-outer-local
fun nm(k: Int): String? = if (k == 0) null else "n${k}"
fun main(): Unit { val d = "d${1}"
    val r = nm(0) ?: d
    println(r) }
```

绕行：

```koven fix-elvis-moves-outer-local
fun nm(k: Int): String? = if (k == 0) null else "n${k}"
fun main(): Unit { val d = "d${1}"
    val r = nm(0) ?: d.clone()
    println(r) }
```

### Elvis 接具名字符串形参

```koven limit-elvis-borrowed-string
fun nm(k: Int): String? = if (k == 0) null else "n${k}"
fun p(s: String): Unit { println(nm(0) ?: s) }
fun main(): Unit { p("d") }
```

绕行：

```koven fix-elvis-borrowed-string
fun nm(k: Int): String? = if (k == 0) null else "n${k}"
fun p(s: String): Unit { println(nm(0) ?: s.clone()) }
fun main(): Unit { p("d") }
```

### 块体里 `return when` 的分支产生自有 Elvis

```koven limit-return-block-when
fun nm(k: Int): String? = if (k == 0) null else "n${k}"
fun f(k: Int): String { return when (k) { 0 -> nm(0) ?: "x"; else -> "a" } }
fun main(): Unit { println(f(0)) }
```

绕行：

```koven fix-return-block-when
fun nm(k: Int): String? = if (k == 0) null else "n${k}"
fun f(k: Int): String = when (k) { 0 -> nm(0) ?: "x"; else -> "a" }
fun main(): Unit { println(f(0)) }
```

### `own` 形参上的 `?.`

```koven limit-own-param-safe-call
class C(val n: Int)
fun t(own x: C?): Int = x?.n ?: 0
fun main(): Unit { println("${t(C(3))}") }
```

绕行：

```koven fix-own-param-safe-call
class C(val n: Int)
fun t(x: C?): Int = x?.n ?: 0
fun main(): Unit { println("${t(C(3))}") }
```

### `when` 判空借用的 `Box<T>?` 后读内容

```koven limit-when-nullable-box
value class V(val n: Int)
fun f(b: Box<V>?): Int { return when (b) { null -> 1; else -> b.value.n } }
fun main(): Unit { println("${f(Box(V(2)))}") }
```

绕行：

```koven fix-when-nullable-box
value class V(val n: Int)
fun f(b: Box<V>?): Int { if (b == null) { return 1 }
    return b.value.n }
fun main(): Unit { println("${f(Box(V(2)))}") }
```

### 临时对象的可空字段接 `?.`

```koven limit-nullable-field-temporary-owner
class C(val o: List<Int>?)
fun mk(): C = C(listOf(1, 2))
fun main(): Unit { println("${mk().o?.size ?: 0}") }
```

绕行：

```koven fix-nullable-field-temporary-owner
class C(val o: List<Int>?)
fun mk(): C = C(listOf(1, 2))
fun main(): Unit { val c = mk()
    println("${c.o?.size ?: 0}") }
```

### 用过 `MutableMap.remove` 的程序里用 `when` 判空同一可空类型

值类型 `V` 是带自有载荷的枚举时，程序只要有 `MutableMap<K, V>.remove`，对 `V?` 形参、循环元素或下标元素的
`when (x) { null -> … }` 就无法编译。改用 `if`，或用普通 `class` 包一层作 Map 的值。

```koven limit-map-remove-nullable-when
enum class W { N, C(s: String) }
fun f(x: W?): Unit { when (x) { null -> println("null"); else -> println("v") } }
fun main(): Unit { var m = mutableMapOf<Int, W>()
    m[1] = W.C("a")
    m.remove(1)
    f(null)
    f(W.N) }
```

绕行：

```koven fix-map-remove-nullable-when
enum class W { N, C(s: String) }
class Item(val w: W)
fun f(x: W?): Unit { when (x) { null -> println("null"); else -> println("v") } }
fun main(): Unit { var m = mutableMapOf<Int, Item>()
    m[1] = Item(W.C("a"))
    m.remove(1)
    f(null)
    f(W.N) }
```

### 直接遍历临时容器时用 `if` 判空枚举元素

```koven limit-temporary-source-nullable-if
enum class W { N, C(s: String) }
fun main(): Unit { for (x in listOf<W?>(null, W.N)) {
        if (x == null) { println("null") } else { println("v") } } }
```

绕行：先绑定容器。

```koven fix-temporary-source-nullable-if
enum class W { N, C(s: String) }
fun main(): Unit { val xs = listOf<W?>(null, W.N)
    for (x in xs) {
        if (x == null) { println("null") } else { println("v") } } }
```

## 闭包与函数值

### lambda 块尾交付堆局部

```koven limit-lambda-tail-heap-local
fun ap(f: (Int) -> String): String = f(2)
fun main(): Unit { println(ap({ x -> val y = "c${x}"; y })) }
```

绕行：

```koven fix-lambda-tail-heap-local
fun ap(f: (Int) -> String): String = f(2)
fun main(): Unit { println(ap({ x -> "c${x}" })) }
```

### 函数值的可空结果直接接 Elvis

```koven limit-nullable-callback-result
fun ap(f: () -> Int?): Int = f() ?: -1
fun main(): Unit { println("${ap({ 3 })}") }
```

绕行：

```koven fix-nullable-callback-result
fun ap(f: () -> Int): Int = f()
fun main(): Unit { println("${ap({ 3 })}") }
```

### 函数值带 `String?` 形参

```koven limit-nullable-callback-parameter
fun ap(f: (String?) -> Int): Int = f("a")
fun main(): Unit { println("${ap({ s -> if (s == null) 0 else 1 })}") }
```

绕行：

```koven fix-nullable-callback-parameter
fun ap(f: (String) -> Int): Int = f("a")
fun main(): Unit { println("${ap({ s -> 1 })}") }
```

### 直接调用返回的闭包

```koven limit-call-returned-closure
fun add(a: Int): (Int) -> Int = move { b -> a + b }
fun main(): Unit { println("${add(1)(2)}") }
```

绕行：

```koven fix-call-returned-closure
fun add(a: Int): (Int) -> Int = move { b -> a + b }
fun main(): Unit { val f = add(1)
    println("${f(2)}") }
```

### 方法返回闭包

```koven limit-method-returned-closure
class C(val k: Int) { fun go(): () -> Int { val d = this.k
        return move { d } } }
fun main(): Unit { val c = C(3)
    val f = c.go()
    println("${f()}") }
```

绕行：

```koven fix-method-returned-closure
class C(val k: Int)
fun go(c: C): () -> Int { val d = c.k
    return move { d } }
fun main(): Unit { val c = C(3)
    val f = go(c)
    println("${f()}") }
```

### 返回的闭包里插值对象的 String 字段

```koven limit-returned-closure-string-field
class C(val name: String)
fun mk(own x: C): () -> Unit = move { println("n=${x.name}") }
fun main(): Unit { val f = mk(C("a")); f() }
```

绕行：

```koven fix-returned-closure-string-field
class C(val name: String)
fun mk(own x: C): () -> Unit = move { println(x.name) }
fun main(): Unit { val f = mk(C("a")); f() }
```

## 字段、元素与临时对象

### 方法内用 `borrow val` 借 `this` 的字段

```koven limit-borrow-this-field
class C(val xs: List<Int>) { fun f(): Int { borrow val q = this.xs
        return q.size } }
fun main(): Unit { val c = C(listOf(1, 2)); println("${c.f()}") }
```

绕行：

```koven fix-borrow-this-field
class C(val xs: List<Int>) { fun f(): Int { return this.xs.size } }
fun main(): Unit { val c = C(listOf(1, 2)); println("${c.f()}") }
```

### `Rc<值类>` 直接读标量字段

```koven limit-rc-value-class-field
value class V(val n: Int)
fun main(): Unit { val x = Rc(V(5))
    println("${x.value.n}") }
```

绕行：

```koven fix-rc-value-class-field
class V(val n: Int)
fun main(): Unit { val x = Rc(V(5))
    println("${x.value.n}") }
```

### 临时对象的字段作 Map 键

```koven limit-temporary-key-field
class C(val n: Int)
fun mk(): C = C(1)
fun main(): Unit { val m = mapOf(1 to 2)
    println("${mk().n in m}") }
```

绕行：

```koven fix-temporary-key-field
class C(val n: Int)
fun mk(): C = C(1)
fun main(): Unit { val m = mapOf(1 to 2)
    val k = mk().n
    println("${k in m}") }
```

### 临时对象的字段直接 `.clone()`

```koven limit-temporary-field-clone
class C(val s: String)
fun mk(): C = C("a")
fun main(): Unit { println(mk().s.clone()) }
```

绕行：

```koven fix-temporary-field-clone
class C(val s: String)
fun mk(): C = C("a")
fun main(): Unit { val c = mk()
    println(c.s.clone()) }
```

### 直接查询元素里的 Map

```koven limit-list-of-map-element
fun main(): Unit { val ms = listOf(mapOf(1 to 2))
    println("${ms[0].size}") }
```

绕行：

```koven fix-list-of-map-element
fun n(m: Map<Int, Int>): Int = m.size
fun main(): Unit { val ms = listOf(mapOf(1 to 2))
    println("${n(ms[0])}") }
```

## 循环

### 遍历一个元素时整体替换另一个元素

```koven limit-replace-sibling-element
fun main(): Unit { val g = mutableListOf(mutableListOf(1), mutableListOf(2))
    for (x in g[0]) { g[1] = mutableListOf(x, 9) }
    println("${g[1].size}") }
```

绕行：

```koven fix-replace-sibling-element
fun main(): Unit { val g = mutableListOf(mutableListOf(1), mutableListOf(2))
    var n = 0
    for (x in g[0]) { n = x }
    g[1] = mutableListOf(n, 9)
    println("${g[1].size}") }
```

### 外层遍历临时容器、内层遍历字段并 `return`

```koven limit-nested-loop-temporary-source
class C(val ys: List<Int>)
fun f(c: C): Int { for (y in listOf(1)) { for (x in c.ys) { return x } }
    return 9 }
fun main(): Unit { println("${f(C(listOf(4)))}") }
```

绕行：

```koven fix-nested-loop-temporary-source
class C(val ys: List<Int>)
fun f(c: C): Int { val os = listOf(1)
    for (y in os) { for (x in c.ys) { return x } }
    return 9 }
fun main(): Unit { println("${f(C(listOf(4)))}") }
```

### 遍历别名的循环内再遍历临时容器并 `return`

```koven limit-nested-literal-loop-alias
fun f(c: List<Int>): Int { borrow val a = c
    for (x in a) { for (y in listOf(1)) { return x } }
    return 9 }
fun main(): Unit { println("${f(listOf(4))}") }
```

绕行：

```koven fix-nested-literal-loop-alias
fun f(c: List<Int>): Int {
    for (x in c) { for (y in listOf(1)) { return x } }
    return 9 }
fun main(): Unit { println("${f(listOf(4))}") }
```

### `while` 内的 `for` 与分支同时输出插值

```koven limit-while-for-interpolation
fun main(): Unit { var i = 0
    while (i < 3) { for (x in listOf(1)) { println("${x}") }
        if (i == 1) { println("a") }
        i += 1 } }
```

绕行：

```koven fix-while-for-interpolation
fun show(xs: List<Int>): Unit { for (x in xs) { println("${x}") } }
fun main(): Unit { val xs = listOf(1)
    var i = 0
    while (i < 3) { show(xs)
        if (i == 1) { println("a") }
        i += 1 } }
```

## 不在本页实测范围内的边界

以下写法不满足上面“`check` 通过、`build` 失败”的形式，因此只作说明：

- `kovenc check` 就以 `ownership analysis contains deferred codegen facts` 拒绝：泛型 `own` 实参只在一个分支返回，
  以及 `hs[0].xs[0] = 1` 这类对元素字段中的容器按下标写入。前者改用具体类型，后者可整体替换元素：`hs[0] = H(…)`。
- 函数值存入 `List`、`Map` 或对象字段会报 L0145；命令表可改用枚举加 `when`。
- `xs.first()` 等借用结果不能直接参与算术、拼接或再调用方法（L0164），先用 `borrow val` 绑定。
- 析构沿所有权递归进行。层数达到数万的递归结构（例如很长的单链）析构时可能耗尽线程栈。

## 非空 `mapOf(...)` / `mutableMapOf(...)`

已解除：带实参的 `mapOf("a" to 1, ...)`／`mutableMapOf(...)` 在普通函数和泛型函数里都能原生构建运行
（见 [SPEC-0968](../archive/specs/0968-non-empty-map-of.md)）。本节只保留供旧链接定位，不再有限制条目。

## `View` 上的 `koven.algorithms` 的 `map`

已解除：[视图映射](../archive/specs/1050-view-map-initializer.md)支持只读回调；
`List<Int>` 与其借出视图（见 [SPEC-1109](../archive/specs/1109-synchronous-list-callback-captures.md)）、
`Array<Int>` 与 `MutableList<Int>`（见 [SPEC-1113](../archive/specs/1113-array-mutable-list-map-captures.md)）
的内联 `map` 回调均已支持通过直接赋值或复合赋值（见 [SPEC-1135](../archive/specs/1135-inout-and-callback-compound-assignment.md)）
更新局部 `Int` 计数器并返回 `Int`。本节只保留供旧链接定位，不再有限制条目。

## 循环体内的借用局部

已解除：Guide v0.95 启用的循环体内借用局部（R-loop）已接入所有权细化层原生构建运行
（见 [SPEC-1022](../archive/specs/1022-e3-loop-borrow-locals-native.md)）。本节只保留供旧链接定位，不再有限制条目。

# 已知限制

> **性质**：教程辅助页 · **状态**：current · **读取时机**：程序通过 `kovenc check` 却在 `kovenc build`／`run` 失败时 · **唯一真源**：本页与 `known-limitations.json`

下列程序都符合[现行 Guide](../guide/README.md)，`kovenc check` 通过，但当前原生后端还不能编译，
`kovenc build`／`run` 以退出码 2 失败。每条给出可运行的绕行写法。`scripts/check_known_limitations.py`
逐条实测：限制不再复现或绕行写法输出不符时检查失败，本页随之删改，不会过期。

## 循环

### 写兄弟元素的同一循环里整体使用容器所属的对象

遍历 `k.g[0]` 时可以写 `k.g[1]`、读写 `k` 的其他字段；把 `k` 本身传给函数时，编译器还不能证明两者互不影响。

```koven limit-whole-owner-in-sibling-loop
class K(val g: MutableList<MutableList<Int>>, val n: Int)
fun show(k: K): Unit { println("${k.n}") }
fun main(): Unit { val k = K(mutableListOf(mutableListOf(1), mutableListOf(2)), 7)
    for (x in k.g[0]) { k.g[1].add(x)
        show(k) } }
```

绕行：

```koven fix-whole-owner-in-sibling-loop
class K(val g: MutableList<MutableList<Int>>, val n: Int)
fun show(n: Int): Unit { println("${n}") }
fun main(): Unit { val k = K(mutableListOf(mutableListOf(1), mutableListOf(2)), 7)
    for (x in k.g[0]) { k.g[1].add(x)
        show(k.n) } }
```

## 闭包

### 修改外部变量的闭包再被另一个闭包捕获

修改外部 `var` 的 lambda 可以绑定到局部、反复调用，也可以传给借用形参；再由另一个 lambda 捕获还不能编译。

```koven limit-captured-mutating-closure
fun main(): Unit { var c = 0
    val add = { c += 1
        println("${c}") }
    val twice = { add()
        add() }
    twice() }
```

绕行：

```koven fix-captured-mutating-closure
fun run(action: () -> Unit): Unit { action()
    action() }
fun main(): Unit { var c = 0
    val add = { c += 1
        println("${c}") }
    run(add) }
```

## 不在本页实测范围内的边界

以下写法不满足上面“`check` 通过、`build` 失败”的形式，因此只作说明：

- `kovenc check` 就以 `ownership analysis contains deferred codegen facts` 拒绝：泛型 `own` 实参只在一个分支返回，
  以及 `make()[0].xs[0] = 1` 这类对临时容器的元素字段按下标写入。前者改用具体类型，后者先把容器绑定到局部。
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

## 经字段或 `inout` 容器，在遍历一个元素时整体替换另一个元素

已解除：见 [SPEC-1569](../archive/specs/1569-v1-adjacent-gaps.md)。本节只保留供旧链接定位，不再有限制条目。

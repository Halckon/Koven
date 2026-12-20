# 已知限制

> **性质**：教程辅助页 · **状态**：current · **读取时机**：程序通过 `kovenc check` 却在 `kovenc build`／`run` 失败时 · **唯一真源**：本页与 `known-limitations.json`

下列程序都符合[现行 Guide](../guide/README.md)，`kovenc check` 通过，但当前原生后端还不能编译，
`kovenc build`／`run` 以退出码 2 失败。每条给出可运行的绕行写法。`scripts/check_known_limitations.py`
逐条实测：限制不再复现或绕行写法输出不符时检查失败，本页随之删改，不会过期。

## 非空 `mapOf(...)` / `mutableMapOf(...)`

已解除：带实参的 `mapOf("a" to 1, ...)`／`mutableMapOf(...)` 在普通函数和泛型函数里都能原生构建运行
（见 [SPEC-0968](../archive/specs/0968-non-empty-map-of.md)）。本节只保留供旧链接定位，不再有限制条目。

## `View` 上的 `koven.algorithms` 的 `map`

[视图映射](../archive/specs/1050-view-map-initializer.md)支持只读回调。
对 `List<Int>` 和从它借出的视图，内联回调还可以[更新局部计数器](../archive/specs/1109-synchronous-list-callback-captures.md)并返回 `Int`。
使用 `calls = calls + 1`。在此回调里写 `calls += 1` 仍会在原生构建时报 `UnsupportedNode`。
例如对 `listOf(1, 2, 3)` 先调用 `drop(1)`，再把每项乘二，会依次得到 4、6，计数器为 2。
空视图的计数器保持不变。见[原始示例与双入口验证](../../crates/lang-cli/tests/native_cli/collection_algorithms.rs)。

把同样的回调用在 `Array<Int>` 或 `MutableList<Int>` 上，原生构建仍会报 `UnsupportedNode`。
下面以数组为例。

```koven limit-map-captured-counter
import koven.algorithms.*
fun main() {
  val xs = arrayOf(2, 3)
  var calls = 0
  val ys = xs.map { x ->
      calls = calls + 1
      x * 2
  }
  println("${ys[0]} ${ys[1]} ${calls}")
}
```

需要计数时，可以用 `for` 按原顺序处理元素，将计算结果追加到可变列表。

```koven fix-map-captured-counter
import koven.algorithms.*
fun main() {
    val xs = arrayOf(2, 3)
    var calls = 0
    var ys = mutableListOf<Int>()
    for (x in xs) {
        calls = calls + 1
        ys.add(x * 2)
    }
    println("${ys[0]} ${ys[1]} ${calls}")
}
```

## 循环体内的借用局部

已解除：Guide v0.95 启用的循环体内借用局部（R-loop）已接入所有权细化层原生构建运行
（见 [SPEC-1022](../archive/specs/1022-e3-loop-borrow-locals-native.md)）。本节只保留供旧链接定位，不再有限制条目。

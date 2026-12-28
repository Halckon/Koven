# SPEC-1395：循环绑定与解构绑定按稳定 place 收窄

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `for` 或解构引入的名字在判空、`is` 之后能怎样使用时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `d303752a4` |
| 所属 Phase | 2–4 |
| 路线图 | [N03、N08](../../roadmap/by-stage.md) |
| 规范 | [Guide 06 `when` 穷尽性与 Smart Cast](../../guide/06-blocks-control-flow.md#when-穷尽性与-smart-cast)、[Guide 09](../../guide/09-nullability-errors.md)；实现 v0.101 已启用条文 |

此前 `for (x in xs)` 的 `x` 判空后仍是 `T?`，只能先复制到局部再判断；元素不可复制时没有等价写法。

## 目标与边界

- `for (x in c)`、`for ((a, b) in c)`、`for ((k, v) in m)` 与 `val (a, b) = e` 引入的名字，在 `!= null`、`== null` 后离开、`&&`、`is`、`!is`、`when` 与 Elvis 中收窄，规则与 `val` 局部相同。
- 顺序容器和 Map 的绑定以共享借用交付，收窄后只读：不能移动载荷（`L0133`），也不能写它的字段（`L0134`）。数值循环绑定和局部解构绑定自有存储。
- 事实只在建立它的分支与本轮内成立，不带入下一轮。
- `continue`、`break`、`return`、`?` 离开时，先归还收窄视图，再归还元素、析构自有值。
- 借用枚举的 `is` 测试与载荷读取由原生阶段统一处理，因此借用形参 `e: Ev` 的 `if (e is X)`、`e !is X` 与 `e is X && …` 也随之接通。

### 显式边界

原生阶段对下列写法仍报 `UnsupportedNode`，把循环提到函数里或先取局部即可绕开：

- 可空枚举先判空、再在内层 `if (e is X)`；借用形参同样如此，与循环无关。
- `Map<K, String?>` 的分量在 `if (v != null) { … }` 内读取：这类比较仍走只判存在的旧路径。`if (v == null) { continue }` 之后读取可用，其他载荷类型不受影响。
- `for` 循环体内再嵌套 `while`，以及遍历 `inout` 形参容器。
- `borrow val v = xs.drop(1)` 之后在同一函数内 `for (x in v)` 并判空；`View<T>` 形参可用。

## 验收

`loop_binding_narrowing`（两个原生入口）覆盖三种顺序容器、View、Map 分量、循环与局部解构，核对输出、析构次数与次序，以及早退路径；前端 `loop_and_destructured_bindings_narrow_within_their_branch` 核对事实的作用范围。

## 后续更新（2026-12-29）

独立复核发现局部解构得到的 MoveOnly 可空绑定不能作 Elvis 左侧：`val (a, b) = U("x", 1)` 之后，`a ?: "z"`、`val c = a ?: return`、`a ?: continue` 报 `UnsupportedNode`。左侧准入只查 `val`、`var` 形成的局部，漏了解构绑定。现与普通 `val` 相同：载荷移出一次，另一个分量仍按逆序析构。

边界不变：循环解构的绑定是共享借用，`for ((a, b) in xs) { a ?: "z" }` 对 MoveOnly 分量仍报 `L0133`。右侧移走另一个具名绑定（`a ?: b ?: R(9)`）仍报 `UnsupportedNode`，与普通 `val` 一致（E2/E3）。

验收：`destructured_bindings_fall_back_through_elvis`（两个原生入口），含析构次序。

# SPEC-1399：Elvis 左侧直接接调用与元素

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `find(xs, 2) ?: 0`、`m.remove("a") ?: "n"`、`xs[0] ?: 0`、`C(1, name() ?: "x")` 时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | SPEC-1394 的提交 `af9ab0b6e` |
| 所属 Phase | 4 |
| 路线图 | [N03、L20](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md)；不改语言语义，前端早已接受这些写法 |

此前 Elvis 左侧只认少数几种实参形状，其余要先绑定局部。左侧其实总是先于分流完整求值，实参的借用与
临时值在调用返回时已经结束，因此不必再按实参形状区分：能否降级交给普通调用的准入判断。

## 目标与边界

左侧（结果为 `T?`，`T` 可复制或为 `String`、对象、枚举、值类、容器）：

- 任意普通函数、方法和泛型实例的调用，实参不限：`find(xs, 2)`、`toInt("${s}")`、`b.f(2)`、`eat(Res(1), 0)`。
- `m.remove(k)`、`s.checkedPlus(t)`、通道的 `receive()`。
- 可复制的可空元素：`xs[0] ?: 0`，`xs` 为 `List<Int?>`。

产生自有值的 Elvis 可以出现在更多位置：

- 构造实参（含具名实参）、`listOf` 等构造的元素、`xs.add(v)`、`m.put(k, v)`。
- 函数与方法的任意位置实参，前面的实参可以是自有临时值：`two(Res(1), name(0) ?: "x", res(0) ?: Res(2))`。
  方法的接收者须为共享借用的 `this`、局部名字或它们的字段链。
- 赋值 `c.name = v`、`this.s = v`、`m[k] = v`、`xs[i] = v`；键与下标先于右侧求值，旧值析构一次。
- 上述位置里外层 Elvis 的右侧：`vs.add(find(0) ?: V(name(2) ?: "q", 1))`。

共同保证：左侧的临时实参恰好释放一次，且先于右侧求值；右侧只在为空时求值；右侧 `return`、`continue`
离开时左侧已清理，同一表达式里先求值的资源随离开析构。

实现上，四个只认特定实参形状的判断被一个通用判断取代并删除。

### 显式边界

以下写法仍报 `UnsupportedNode` 或内部错误，先绑定局部即可：

- `inout` 接收者的方法实参：`w.up(name(0) ?: "x")`。
- 临时容器的可空元素：`make()[1] ?: 0`；容器是具名位置或字段时可用。
- 产生自有值的 Elvis 作算术操作数的读取来源：`(name(1) ?: "n").length + 1`。
- 可空元素直接作 `when` 主体：`when (xs[1]) { null -> … }`。
- 右侧移走外层局部：`name(0) ?: d`（普查 N03 第 8 行，E2/E3）。
- `if`、`when` 作值的分支里移出已收窄的绑定（普查 N03 第 7 行）。
- 产生自有值的 Elvis 作 lambda 体的结果：`{ k -> name(k) ?: "x" }`；可复制的结果可用。
- `val r = if (c) name(0) ?: "t" else "u"`：产生自有值的 Elvis 作局部初始化里 `if` 的分支值。

## 验收

`native_cli elvis_call_left`（5 例，均跑两个原生入口）核对结果、求值次序、析构次数与次序，以及右侧提前离开的路径。

## 本地实测

macOS arm64，LLVM 21.1.8；只选相关用例，其余交给 PR 的 CI。

| 检查 | 结果 |
|---|---|
| `lang-cli --test native_cli`：`elvis nullable narrowed value_class element or_null container construct unsupported field loop_binding checked_ channel map_` | 780 过，0 败，1 忽略（原有）；含 SPEC-1394 的 5 例 |
| `lang-codegen --lib`：`elvis nullable refine_subset value_class n09 field_borrow argument safe_` | 944 过，0 败，2 忽略（原有） |
| 5 个验收程序与 5 个写入、早退探针的 `leaks --atExit` | 0 泄漏 |
| `lang-codegen`、`lang-cli` 的 clippy | 通过 |

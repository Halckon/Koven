# SPEC-1394：判空后的可空值类按非空值类使用

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `val u: User? = find()` 判空后读字段、`find() ?: return` 与 `"${x[0]}"` 时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `a9f5e7b8c` |
| 所属 Phase | 4 |
| 路线图 | [N03、L20](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md)、[Guide 11](../../guide/11-copyability-layout-construction.md)；不改语言语义，前端早已接受这些写法 |

此前含 `String`、对象或容器的值类（以下称 MoveOnly 值类）一旦可空，判空后只能整体传给函数，读字段会报内部错误，也不能接 `?:`。

## 目标与边界

- 判空后（`if`、早退、`&&`、`||`、`when` 的 `else`）只借用载荷，不整体移走：读字段与多层字段、调方法、插值、判等，以及把 `String`、对象、内层值类字段作借用实参。读完仍归原绑定，作用域结束时析构一次。
- 整体移走：移入新绑定、`own` 实参、`return`。移走后原绑定不再析构载荷。
- Elvis：左侧是调用或具名可空绑定，右侧产生同类型的值，或 `return`、`continue`。右侧只在为空时求值，载荷中的资源各析构一次。
- `removeAtOrNull`、`removeLastOrNull` 取出的 MoveOnly 值类元素随之可用（L20）。
- `List<T>?`、`MutableList<T>?` 判空后，插值里可以直接读元素及其字段：`"${x[0]}"`、`"${r[0].name}"`。
- 非空的自有值类局部原先不能写 `r.name.length`，也不能把对象或内层值类字段借给函数；`find() ?: return` 之后正需要这些写法，因此与判空后的读取走同一条借用路径。

E5 台账 B2（可空的带资源聚合）同根，一并覆盖：`Msg?`、带 `deinit` 字段的 `W?`、`MutableList<Tok>?`、`Result<Tok, String>`，以及经 `receive()` 收到的值类消息先绑定、再判空读取。

### 显式边界

以下写法仍报 `UnsupportedNode` 或内部错误，非空值类同样如此，不是可空引起的：

- 临时值类直接作 `println` 实参：`println(User("a", 1).name)`、`println(find(1)!!.name)`。先绑定即可。
- 值类里的可空标量字段作 Elvis 左侧：`x.port ?: 0`，`port` 为 `Int?` 且值类另含 MoveOnly 字段。
- 字段投影判等：`x.inner == y.inner`，`inner` 是 MoveOnly 值类（普查 L1 第 2 行）。
- 字段本身判空：`b.o != null`（普查 G2）。

分支里移走 `var` 的载荷、随后又给它重新赋值，仍由前端报 `deferred codegen facts`（E2/E3）。

## 验收

`native_cli narrowed_value_class`（5 例，均跑两个原生入口）核对输出、析构次数与次序、早退、右侧按需求值、整体移走、取出元素、可空列表与非空自有局部。

## 本地实测

macOS arm64，LLVM 21.1.8；只选相关用例，其余交给 PR 的 CI。

| 检查 | 结果 |
|---|---|
| `lang-cli --test native_cli`：`narrowed elvis nullable value_class field_containers safe_ or_null loop_binding` | 507 例中 506 过；失败的 1 例是新用例误用了上面 E2/E3 的写法，改写后两个入口的结果随后与 SPEC-1399 一起复跑确认 |
| Elvis、取出元素、可空列表、循环、资源值类等 9 个程序的 `leaks --atExit` | 0 泄漏 |

## 后续更新（2026-12-29）

独立复核发现途经值类的多层字段不能作接收者：`w.v.name.length` 报 `UnsupportedNode`，其中 `w` 为 `W(val v: S, val k: Int)`。原因是准入只认途经普通 class 的字段链，降级端本来就沿任意字段链逐层借用。现已接通，`w` 可以是形参、判空后的 `W?`、局部、`own` 形参、容器元素或循环绑定；`len(w.v.name)` 作借用实参同样可用。

同根的 `this.name.length` 也已接通：此前值类方法体内连单层 `String` 字段都不能作接收者或借用实参。

仍不支持，先绑定局部或改传临时值即可：

- lambda 体内的字段接收者：`{ w -> w.name.length }`。
- 具名的 MoveOnly 值类传给可空借用形参：`f(s)`，`f` 的形参为 `S?`；传临时值可用。
- 普通 class 的 `Box<T>?`、`List<T>?` 字段：`class H(val o: Box<S>?, val t: Int)` 建值即报 `UnsupportedNode`，与读取方式无关。

验收：`nested_value_class_strings_lend_in_place`（两个原生入口）。两条断言旧拒绝的 SSA 测试改为正向：`direct_readonly_string_field_is_lent_from_the_receiver` 与 `borrow_value_field_nested_string_is_lent_in_place`，核对就地借用、逐层归还且不复制。

[SPEC-1525](1525-v1-n03-nullable-owner-fields.md) 随后接通了上面列出的具名值类实参 `f(s)` 与普通 class 的可空堆字段。

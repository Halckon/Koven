# SPEC-1521：借用结果直接用在只读位置

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `xs.first()`、`m.requireValue(k)` 等借用结果能否不经 `borrow val` 直接使用时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `1977225c9` |
| 所属 Phase | 3–4 |
| 路线图 | [S3](../../roadmap/by-stage.md) |
| 规范 | [Guide 10 普通借用结果与显式局部绑定](../../guide/10-ownership-borrowing-drop.md#普通借用结果与显式局部绑定)；实现 v0.103 已启用条文 |

此前读一下首元素也要先写 `borrow val x = xs.first()`。现在插值、比较和只读字段可以直接用借用结果：

```kotlin
import koven.algorithms.*

println("${xs.first()} ${m.requireValue(k)}")
if (xs.last() == 1) { … }
val n = people.first().age
```

## 依据

Guide 10 规定借用结果可以同步使用，不能成为 owned 值；来源借用须延续到结果的最后使用。上述三类位置只读取操作数，使用在表达式内结束。插值形式由用户于 2026-12-26 同意补上。本片不改 Guide。

## 目标与边界

- 适用于一切普通借用结果：`first`、`last`、`requireValue`、用户声明的 `borrow U from p` 函数与方法。来源须是稳定 place，包括字段、`borrow val` 名字和 `inout` 形参。
- 插值与六个比较的任一侧接受借用结果，也接受其字段链（`xs.first().name`）。
- 可复制字段（`xs.first().age`）可用在任何取值位置，包括算术、实参、`return` 与赋值右侧；字段在读取处复制。
- 来源从调用返回起借到整个字符串或整个比较完成；同一表达式随后改写或移走来源报 `L0135`，先改写再读取合法。单独读取的可复制字段只借到该成员读完。
- 使用完成后来源立即可改写、可移走，也在此之后才按最后使用析构。
- `val x = xs.first()` 与 `own` 实参仍报 `L0163`；临时来源仍报 `L0164`；空容器与缺失的键照常 abort。

### 仍不支持

以下写法仍报 `L0164`，可先用 `borrow val` 取名：

- 直接作算术或 `String` 拼接的操作数（`xs.first() + 1`、`"a" + ss.first()`）。Guide 没有把借用结果列为这些运算的操作数，本片不扩。
- 作 `when` 主体、Elvis 左侧的不可复制字段、下标，以及 `requireValue` 的 `String` 键。
- 在结果上调用方法或读长度：`xs.first().describe()`、`m.requireValue(k).size`、`ss.first().length`。
- 不可复制的字段作 `Borrow` 实参：`println(xs.first().name)`；改写成插值即可。

原生阶段报 `UnsupportedNode`：`inout fun` 内以 `this` 的字段为来源（`this.xs.first()`），`borrow val` 同样如此。

## 实现

- 前端在使用处登记 `BorrowReadFact`（以结果调用为键），把来源借用交给外围运算持有；析构规划据此把来源留到运算完成。
- 后端按该事实调用一次借用函数：可复制的结果读出后立即归还借用，其余作共享视图参与运算，完成后逆序归还。
- 影子内核不表达这类延续，按范围外处理，不参与对照。

## 验收

- 前端 `a_result_is_read_in_place_and_the_source_is_free_afterwards`、`the_source_stays_borrowed_until_the_whole_use_completes`、`owned_uses_other_operators_and_temporary_sources_stay_rejected`。
- 原生 `results_are_read_in_interpolations_comparisons_and_members`、`the_source_outlives_the_use_and_early_exits_release_it_once`、`an_empty_container_or_a_missing_key_still_aborts`。
- `lang-frontend` 全部测试目标首轮 4976 过、2 败、31 忽略；2 败是两处旧的 `L0164` 预期，更新后重跑所在目标全过。
- `lang-codegen` 库测试定向过滤两轮：1813 过、0 败、10 忽略；1099 过、0 败、73 忽略。
- `native_cli` 定向过滤 858 过、0 败、6 忽略，另加时间、文本、IO 与退出相关 84 过、0 败。
- `leaks --atExit` 抽查约 20 个程序，0 泄漏；两种影子模式各 6 个程序，0 分歧。
- 未运行：Linux、全量 `native_cli` 与全量 `lang-codegen`。

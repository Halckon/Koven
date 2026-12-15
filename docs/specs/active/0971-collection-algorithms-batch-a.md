# SPEC-0971：owned 集合算法 S3 批次 A（map / fold / contains / indexOf）

> **性质**：交付合同和验收账本 · **状态**：approved · **读取时机**：实现或维护 `koven.algorithms` 的 `map`、`fold`、`contains`、`indexOf` 时 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | approved |
| 所属 Phase | 5（可信标准源 `.ko`）；2（标准源授权与成员定型回归）；3（回调与 receiver 借用回归）；4 复用既有调用、闭包与 `List(size, init)` lowering |
| 语言规范 | [Guide 12 只读集合算法与高层基础 API](../../guide/12-collections-destructuring.md#只读集合算法与高层基础-api)（v0.87，[启用账本](../../archive/migrations/v0.87-enablement.md)） |
| 路线图 | S3（批次 A），Z7 |
| 前置 | [SPEC-0966](0966-trusted-extensions.md) 可信扩展声明；[SPEC-0967](0967-lambda-result-inference.md) lambda 结果补解（`map` 的 `R`） |

## 用户决定（2026-12-14）

[提案 §9](../../proposals/v1-undefined-surfaces.md#9-裁定结果2026-12-14)：F1 a（`koven.algorithms`，显式 import）；
F2 限定后是（只读算法在 `Array`/`List`/`MutableList`/`View` 四种 receiver 上同签名，原地算法只给 `Array`/`MutableList`，不在本片）；
F3 a、F6 是（不提供 `filter`、`sorted()`、`reversed()`）；F7 限定后是（左先右后、各求值一次）；
F8：`MoveOnly` 累加器的 `fold` 延后，不用未定签名占位（用户确认）。

## 范围

四个成员 × 四种 receiver（共 16 个声明），签名以 `List<T>` 为例，其他 receiver 只换 receiver 类型：

| 成员 | 签名 |
|---|---|
| `map` | `borrow fun <T, R> List<T>.map(transform: (T) -> R): List<R>`（四种 receiver 的结果都是 `List<R>`） |
| `fold` | `borrow fun <T, R : Copyable> List<T>.fold(initial: R, operation: (R, T) -> R): R` |
| `contains` | `borrow fun <T : Equatable> List<T>.contains(element: T): Boolean` |
| `indexOf` | `borrow fun <T : Equatable> List<T>.indexOf(element: T): Int`（未找到 `-1`；`View` 为相对偏移） |

语义与回调合同以 Guide 12 为准，本 Spec 不复述。

**`fold` 的 v1 签名取舍（据 F8）**：全部形参保持 Borrow，累加器限 `R : Copyable`。这样不对 `MoveOnly` 累加器的 owned 交接
（提案原稿 `own initial: R` 与 `(own R, T) -> R`）作出任何承诺。代价是：日后若放开 `MoveOnly` 累加器且需要把形参改为 `own`，
传入具名函数值（类型为 `(R, T) -> R`）的调用不再匹配，这不是纯增量，届时只能另起名字或另行裁定。见“待用户裁定”第 2 项。

**F7 的落点**：方法调用形态已由现行调用规则保证“receiver 先、实参后、各求值一次”。F7 本身针对的 `x in list`/`x !in list` 糖
移出本片，见下。

## 移出本批

- **顺序容器的 `x in list` / `x !in list`（Q-F7）**：现行 Guide 04 只给 Range 与 Map 定义了 `in`；Map 的 `in` 是无需 import 的
  预声明能力，而本片的 `contains` 只在 `import koven.algorithms` 后可见。`x in list` 是否须先 import、是否作为 `contains` 的语法糖还是
  编译器绑定能力，现行 Guide 没有答案，不在本片补齐。v0.87 条文把它列为非目标。

## 待用户裁定

1. **`x in list` 的可见性**：(a) 作为 `contains` 的糖，仅在 `koven.algorithms` 被 import 时可用（未 import 时如何诊断亦需定）；
   (b) 与 Map `in` 一样为编译器预声明能力，无需 import，`T : Equatable`。裁定后另开 Spec 与 Guide 增量。
2. **`fold` 签名**：(a) 维持本片的 Borrow 形参 + `R : Copyable`（不承诺 owned 交接；日后 MoveOnly 版本不能靠放宽约束纯增量得到）；
   (b) 现在就采用 `own initial: R`、`(own R, T) -> R` 形状并暂限 `R : Copyable`，日后只放宽约束即可（等于提前锁定 owned 交接形状，
   与 F8“不用未定签名占位”是否冲突需用户判断）。本片按 (a) 起草。
3. **`contains`/`indexOf` 对浮点**：按 Guide 03 的 `==`（IEEE 754），`listOf(Double.NaN).contains(NaN)` 为 `false`，与 Kotlin（`equals`，为 `true`）不同。
   本片按现行 `==` 起草，请确认接受这一偏离。

## 设计与实现落点

1. **lang-std**：新增 `crates/lang-std/koven/algorithms/transforms.ko`（`package koven.algorithms`），写出 16 个 `borrow fun` 扩展。
   - `map`：`List<R>(this.size) { i -> transform(this[i]) }`，复用预声明 `List(size, initializer)` 的升序初始化；`View` receiver 需要
     元素索引读取，若现行 View 只有 `for` 迭代原语，则以 `for` + 局部 `MutableList<R>` 收集后再交付 `List<R>` 的路径不可用（`MutableList`
     无 `consume()` 转 `List`），须在实现前核对 View 索引原语是否已由编译器绑定；不新增按算法名的 intrinsic。
   - `fold`/`contains`/`indexOf`：`for` 遍历（`indexOf` 用索引计数），`contains`/`indexOf` 首个相等即 `return`。
2. **lang-cli**：`crates/lang-cli/src/standard_sources.rs` 追加该源并按现有范围源授权方式授予可信扩展身份
   （`authorize_range_source` 或同级授权，不新增第二套授权）；既有标准 descriptor 顺序不变；`standard_sources/tests.rs` 补身份用例。
3. **lang-frontend**：receiver 集合已含四种顺序 receiver，原则上无需改准入。需回归：
   `type_checking/compilation_unit/signatures/trusted_extension.rs`（`R : Copyable`、`T : Equatable` 上界在扩展声明上的检查）、
   `.../bodies/checker/calls/trusted_extension.rs`（同名扩展按 receiver 精确选择，`List`/`MutableList` 不互配）与 SPEC-0967 的唯一候选补解
   在“同名四个 receiver 扩展”下仍只剩一个候选。
4. **lang-codegen**：不改；由 native_cli 验证 Borrow 回调、闭包捕获 Borrow 函数形参与 receiver、泛型实例化。
   `crates/lang-codegen/src/ssa/trusted_extension_tests.rs` 可补一例容器 receiver 的直接调用。
5. **文档**：Guide 02 标准源表已注明续增；Architecture 与已知限制页随实现同步。

## 验收（先写失败测试）

| 项 | 证据 | 结果 |
|---|---|---|
| 未 import `koven.algorithms` 时 `xs.map { ... }` 不可见；import 后四种 receiver 均可调用 | — | 未开始 |
| `listOf(1, 2, 3).map { it * 2 }` 得 `[2, 4, 6]`，`R` 由 lambda 结果得出；`Array`/`MutableList`/`View` 结果均为 `List<R>` | — | 未开始 |
| `map` 对 `MoveOnly` 元素以 Borrow 交付（`{ it.byteLength() }` 合法，`{ it }` 移出报错），回调按升序各调用一次（打印观察） | — | 未开始 |
| `xs.fold(0L) { acc, x -> acc + x }` 求和；空 receiver 返回初值；`R` 为 `MoveOnly`（如 `String`）报 L0115 | — | 未开始 |
| `contains`/`indexOf`：命中、未命中（`-1`）、首个匹配即停止、`View` 相对偏移；`T` 不满足 `Equatable`（普通 class）报 L0161 | — | 未开始 |
| 回调内修改同一容器报 L0135；可变捕获局部 `var` 合法；回调内 `return` 只结束本次回调 | — | 未开始 |
| `List` 扩展不匹配 `MutableList` receiver（各自声明生效，不歧义） | — | 未开始 |
| 回归：`cargo test -p lang-frontend`、`native_cli` 定向、`range_project_cli`、`kovenc standard_sources`、`check_docs` | — | 未开始 |

## 非目标

`filter`、`sorted()`、`reversed()`、原地算法与 `swap`（批次 B）、`MoveOnly` 累加器 `fold`、`x in list`、新增诊断码。

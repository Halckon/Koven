# SPEC-1387：判空后把字段作 `&` 实参

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `x: T?` 判空后的 `f(&x.p)`、`f(&x)` 时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-batch27`，叠在 [SPEC-1386](1386-v1-n03-named-elvis-value.md) 之后 |
| 所属 Phase | 4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md)；不改语言语义 |

## 规范核对

- **字段 `f(&x.p)`：允许。** Guide 10 规定字段声明为 `var`、且普通类字段的 receiver owner 当前可独占时，它是 mutable field place。判空后的自有局部与 `own` 形参满足这个条件，前端也早已接受。
- **整个值 `f(&x)`：不允许，`L0084` 正确。** `&x` 交付的是声明类型为 `T?` 的完整 place；判空只产生只读证明，不改变 place 的类型。形参写成 `inout p: T?` 时可用，调用会终止非空证明。
- 借用形参的字段没有独占权，仍报 `L0134`。

## 目标与边界

- 判空后的自有局部与 `own` 形参，直接字段可作 `&` 实参：可复制标量、`String`、对象、容器与资源字段。非空的 `own` 形参同样可用，此前也不支持。
- 调用返回后仍按非空读取、改写或移走；循环、`when` 分支、短路条件与部分分支内同样可用。
- 同一对象的不同字段可以在一次调用里一起交出：`f(&x.p, &x.k)`。

实现沿用 [SPEC-1377](1377-v1-n03-narrowed-object-mutation.md)：其余实参求值后取出载荷，借出字段，调用返回后装回并重新取得判空视图。

### 显式边界（未纳入本片）

- 同一调用或外层调用还借用着该对象的另一字段（`f(x.p, &x.k)`、`g(x.p, f(&x.k))`）时被拒绝：载荷在借用期间不能取出。可复制字段（`f(x.p.id, &x.k)`）也一样，先存进局部即可避开。嵌套调用的写法显示 `MissingFact`，本片之前就是如此。
- 可空对象本身是 `inout` 形参时，它的字段仍不支持；泛型 `inout x: T` 形参同样如此。
- 多级字段 `f(&x.p.n)`、元素 `f(&xs[i])`、字段本身可空且已判空（`f(&x.o)`）仍不支持。
- `swap`、`replace` 的操作数是判空后对象的字段时仍不支持。

## 验收

`native_cli narrowed_inout_field`（4 例）：各类字段、资源字段替换的析构次数、控制流汇合，以及整个值、借用形参、另一字段仍被借用时的拒绝。

## 本地实测

macOS arm64，LLVM 21.1.8。

| 检查 | 结果 |
|---|---|
| `native_cli narrowed_inout_field` | 4 通过 |
| 79 个探针：构造与析构计数、`leaks`、`MallocScribble` | 可编译的全部平衡、无泄漏；其余被拒绝 |
| `native_cli`（`elvis`、`narrowed`、`nullable`、`inout`、`swap`、`replace`、`conditional` 等过滤，1384/1386/1387 合并后的代码） | 首轮 458 通过，3 个新用例因测试源码或期望次序写错失败；修正后本组新用例 14 例全过 |
| `lang-codegen --lib`（`elvis`、`refine`、`inout`、`element_swap`、`nullable`、`narrowed` 过滤） | 876 通过 |
| clippy（lang-codegen、lang-cli，`--all-targets -D warnings`） | 通过 |

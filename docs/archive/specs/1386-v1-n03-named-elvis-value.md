# SPEC-1386：具名资源与多段 Elvis 产生值

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `a ?: Res(7)`、`a ?: b ?: return -1`，且载荷不可复制时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-batch27`，叠在 [SPEC-1384](1384-v1-n03-named-elvis-exit.md) 之后 |
| 所属 Phase | 4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md)；不改语言语义 |

## 目标与边界

- `a ?: Res(7)`：`a` 是自有局部或 `own` 形参，载荷可以带 `deinit`。非空时移出 `a`，右侧不求值；为空时交付右侧的值，空包装没有可析构的载荷。结果按新绑定的词法作用域析构。
- 可用位置与调用结果作左侧时相同（[SPEC-1379](1379-v1-n03-joined-temporaries.md)）：初始化、赋值、`return`、普通函数实参、插值、读取与遍历来源、分支与循环体、表达式体。
- 函数可以有多个 `own` 形参、`inout` 形参，也可以是方法；此前具名左侧只接受唯一的 `own` 形参。
- 右侧可以读取左侧变量，也可以含 `if`、`when`、`?` 或在部分分支 `return`。
- 多段：`a ?: res(n) ?: return -1`、`a ?: res(n) ?: Res(7)`，前一段非空时后面都不求值。多段结果可以直接读取，如 `(a ?: res(n) ?: Res(7)).id`。
- 载荷不带 `deinit` 时，后面各段也可以是具名变量：`a ?: b ?: c ?: return -1`。未走到的变量在跳过的边上析构。

### 显式边界（未纳入本片）

- 后面某段是**带 `deinit` 的具名变量**（`a ?: b ?: …`、`a ?: b`）仍报 `UnsupportedNode`。`a` 非空时 `b` 没有被移走，须活到作用域结束，否则已搬空；这需要条件析构（E2）。先写 `val r = a ?: Res(7)` 或用调用结果作后段即可避开。
- 右侧消费 `own fun` 的 `this`、泛型函数里右侧移走另一个 `T` 形参，原因相同，仍拒绝。
- 带 `deinit` 的左侧只在部分分支移走，仍报「deferred codegen facts」。
- 构造实参、`listOf`、`Ok(...)` 里，前面已有自有实参时，以及 lambda 体内，仍不支持；调用结果作左侧时也一样。
- 读取结果再参与运算（`(a ?: Res(7)).id + 1`）和以多段 Elvis 作遍历来源，仍不支持，调用结果作左侧时也一样；先存进局部即可。

## 验收

`native_cli elvis_named_fallback`（5 例）：形参、局部、调用结果三类来源；各位置交付；多段的求值与析构次序；纯内存多段；条件移动的拒绝。

## 本地实测

macOS arm64，LLVM 21.1.8。

| 检查 | 结果 |
|---|---|
| `native_cli elvis_named_fallback` | 5 通过 |
| 109 个探针：构造与析构计数、`leaks`、`MallocScribble` | 可编译的全部平衡、无泄漏；其余为结构化拒绝 |
| `native_cli`（`elvis`、`narrowed`、`nullable`、`inout`、`swap`、`replace`、`conditional` 等过滤，1384/1386/1387 合并后的代码） | 首轮 458 通过，3 个新用例因测试源码或期望次序写错失败；修正后本组新用例 14 例全过 |
| `lang-codegen --lib`（`elvis`、`refine`、`inout`、`element_swap`、`nullable`、`narrowed` 过滤） | 876 通过 |
| clippy（lang-codegen、lang-cli，`--all-targets -D warnings`） | 通过 |

# SPEC-1563：字段、元素与临时对象作操作数和循环来源

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对临时对象字段的析构、元素内部的不相交证明，或循环来源走哪条降级路径时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | [SPEC-1523](1523-v1-accepted-source-lowering.md)、[SPEC-1520](1520-v1-s3-iterate-places.md)、[SPEC-1560](1560-v1-single-nullable-layout.md) |
| 所属 Phase | 3–4 |
| 路线图 | [S3](../../roadmap/by-stage.md) |
| 规范 | [Guide 10](../../guide/10-ownership-borrowing-drop.md)、[Guide 12](../../guide/12-collections-destructuring.md)；不改语言语义 |

已知限制页「字段、元素与临时对象」和「循环」两节的写法：`kovenc check` 通过，`kovenc build` 报 `UnsupportedNode` 或 `InvalidModel`。

## 范围

| 写法 | 原因 | 现在 |
|---|---|---|
| 方法内 `borrow val q = this.xs` | 独立的绑定检查只认具名局部的字段 | 支持字段链、别名、`this.xs.first()`、`this.m.requireValue(k)`、`this.p.view()`；`inout` 方法可同时写兄弟字段 |
| `rc.value.n`（载荷为值类） | 字段读取没有接受 `Rc` 载荷 | 支持，含多级字段、枚举字段与临时 `Rc` |
| `mk().n in m`、`m[mk().s]`、`mk().m[k]`、`1 in mk().xs`、`mk().xs[i]` | **前端没有登记父对象的析构** | 支持；父对象在查询读完操作数后析构一次 |
| `mk().xs.size`、`mk().s.clone()` | 前端事实齐全，后端不接受临时父对象 | 支持 |
| `ms[0].size`、`ms[i].contains(k)` | Map 接收者没有接受容器元素 | 支持任意层数，只借用元素，下标求值一次 |
| `for (x in g[0]) { g[1] = … }` | 替换要独占整个容器 | 支持自有局部容器；只独占被替换的元素 |
| 遍历临时容器、字段、元素、`borrow val` 别名的任意嵌套，并 `return`／`break` | 函数落到旧降级路径 | 支持 |
| `while`／`loop` 内的 `for` 与分支同时输出插值 | 同上 | 支持 |
| `println(xs[if (b) return 9 else 0])` | 一概拒绝含提前退出的实参 | 支持任意函数的单个借用实参，及 `h.names[…]`、`xs[…].s` |

循环几项不在 E2/E3（SPEC-0341/1408/1446–1451）的有界形状之内：它们不涉及资源 carrier 或闭包传递。

## 临时父对象的析构

`mk().n in m` 等查询对操作数按地址求值，字段读取处因此不清理父对象，查询也没有登记。原先只因后端拒绝才没有泄漏。
现在 Map 查询、顺序容器的 `in` 与下标读取都把父对象登记在自己的完成点；另一操作数或下标提前退出时，跳转先析构父对象，再析构外层局部。
`m.contains(mk().s)` 这类方法调用原本就有登记，不变。

## 路由

遍历临时容器的函数默认走旧降级路径，除非函数里有只有 Refine 能降级的写法。本片把下面三类补进该列表，旧路径遇到它们必然报错，
改走 Refine 不影响原先能编译的程序：

- 来源是字段或元素的 `for`；
- 来源经 `borrow val` 命名的 `for`；
- 含 `Char` 以外格式化片段的插值。

## 验证器

元素内部的借用原先记为未知路径，现在沿用最外层元素的常量下标。放宽的依据：

1. 原规则已判定，同一类型容器中常量下标 `i ≠ j` 的两个**完整**元素不相交，元素借用覆盖它可达的全部存储。
2. 内部借用（子字段、内层元素、借用结果）只触及该元素的子集，所以两侧各取子集后仍不相交。
3. 内层容器可能与外层同类型（`Node` 含 `MutableList<Node>`）。内层自己的下标从不写入路径，`kids[0].kids[1]` 与 `kids[0]`
   的路径同为 `0`，不会因 `1 ≠ 0` 被判为不相交。
4. 路径仍须唯一：合流带来不同来源、下标不是常量时没有证明。

替换元素只写该槽位，不移动缓冲区，因此遍历中的来源、长度与游标不受影响。

## 仍不支持

- `h.g[1] = …`（`h.g` 为字段）或 `inout` 容器，在遍历它的另一个元素时：须先独占容器本身。已写入[已知限制](../../tutorials/known-limitations.md)。
- 遍历 `g[0]` 时 `g[1].add(x)`、`g[1][0] = x`：对元素内容器的写入尚未接入。
- `ms[0].put(k, v)`、`ms[0][k] = v`：同上。
- 临时**容器**的下标里提前退出并借用元素：`println(mk()[if (b) return 9 else 0])`。
- 字段容器或元素字段的下标里含 `?`：`h.names[ix()?]`、`xs[ix()?].s`；`xs[ix()?]` 可用。
- `mk().s?.clone()`、把 `mk().s` 传给 `String?` 形参；`for (x in mk().xs)`（Guide 12 列为延后）。
- `k in ms[0]`、`ms[0][k]` 由前端报 L0136，`mk().s.length`、`mk().m.contains(k)` 报 L0164。

## 验收

- `native_cli place_and_temporary_operands`（10 例，均跑单文件与项目两个入口）：逐条核对输出、只求值一次、正常与提前退出的析构次序。
- `lang-frontend --test ownership_map temporary_queries`（2 例）：每种查询恰有一条父对象析构；提前退出时登记同一对象。
- `verify_ownership::aliases::direct_fields::projection::tests`：不同常量下标的元素内部各深度均可共存；同一下标、运行期下标、
  同类型内层容器的下标均被拒绝。

## 本地实测

macOS arm64；只选相关用例，其余交给 PR 的 CI。

与 SPEC-1560 至 1562 合流后执行：

| 检查 | 结果 |
|---|---|
| `lang-codegen --lib`（`loan-observation-test-support`） | 4618 过，0 败，143 忽略 |
| `lang-frontend` 全部目标 | 全过；`ownership_map` 修正用例后单独重跑 23 过 |
| `native_cli` 相关过滤 | 679 过，0 败，5 忽略 |
| 17 个新增程序 `leaks --atExit` | 0 泄漏（合流前） |

# SPEC-1398：`firstOrNull` 与 `lastOrNull`

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对取首尾元素而不 abort 的写法时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `d303752a4` |
| 所属 Phase | 2、4、5 |
| 路线图 | [L20](../../roadmap/by-stage.md) |
| 规范 | [Guide 12](../../guide/12-collections-destructuring.md#索引是-place不是隐式-owned-返回)；实现 v0.101 已启用条文 |

## 目标与边界

- `Array<T>`、`List<T>`、`MutableList<T>` 与 `View<T>` 提供 `firstOrNull(): T?` 与 `lastOrNull(): T?`，空时返回 `null`。元素须为 `Copyable`，按值复制；元素本身可空时结果仍是 `U?`。
- 与 `getOrNull` 共用一条路径：接收者只求值一次、以共享借用读取，结果可直接接 `?:`、`!!`、判空与 `when`。
- 元素不可复制时与 `getOrNull` 同报 `L0136`；多余实参或谓词报 `L0121`。
- 编辑器补全在元素可复制时列出这两个方法。

### 显式边界

- 类方法内直接返回 `return this.xs.firstOrNull()`，以及泛型函数 `fun <T : Copyable> f(xs: List<T>): T?` 中的调用，原生构建报 `UnsupportedNode`；`getOrNull` 同样如此。方法内的 `?:`、`!!`、判空与先绑定局部可用（[SPEC-1392](1392-v1-field-containers.md)）。
- 带谓词的重载不在条文内，不提供。
- 同一函数内 `borrow val v = xs.drop(1)` 之后写 `v.firstOrNull() ?: x`，原生构建仍报 `UnsupportedNode`：借用局部存活期间不接受 `?:` 的分支。`View<T>` 形参可用。

## 验收

`first_last_or_null`（两个原生入口）覆盖四种接收者的空与非空、可空元素、值类与枚举元素、字段与临时接收者，以及负例；补全由 LSP 定向测试核对。

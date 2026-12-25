# SPEC-1384：具名可空值配合离开的 Elvis 右侧

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `val r = a ?: return -1` 且 `a` 是对象、`String` 或容器时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-batch27` |
| 所属 Phase | 4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md)；不改语言语义，前端早已接受这些写法 |

## 目标与边界

左侧是自有局部或 `own` 形参、载荷为 `String`、容器、普通类（含带 `deinit` 的类）或枚举时，右侧可以是 `return`、`break`、`continue` 等必定离开的表达式：

- 非空时载荷整体移出，左侧变量随之搬空；`var` 之后可以重新赋值。
- 为空时直接离开，其他所有者与已求值的实参照常析构一次。
- 可用于 `val`/`var` 初始化、赋值、`return` 值、实参、读取来源 `(a ?: return -1).id`、遍历来源，以及循环体内；泛型载荷按实例化后的类型移出。
- 右侧可以读取左侧变量，也可以把它整体移走，此时它必为空。
- `continue` 时空值留给下一轮，循环外声明的 `var` 可以在下一轮重新赋值。

此前只有可复制载荷和调用结果可用。空边不单独析构：左侧已证明为空，析构点沿用前端对离开路径的安排。

### 显式边界（未纳入本片）

- 右侧正常产生值而载荷带 `deinit`，以及多段 Elvis，由 [SPEC-1386](1386-v1-n03-named-elvis-value.md) 交付。
- 带 `deinit` 的左侧只在部分分支移走，或在循环外声明、循环内移走，仍报「deferred codegen facts」，与 [SPEC-1365](1365-v1-n03-narrowed-owner-move.md) 的边界相同，需要条件析构（E2）。
- 左侧是借用形参时，移出仍报 `L0133`，这是规范要求。
- 载荷为 `Rc`、`Box`、值类或函数值时仍不支持。
- 作可复制 Elvis 的右侧（`n ?: (a ?: return -1).id`）仍不支持。

## 验收

`native_cli elvis_named_exit`（5 例）：各载荷与位置的移出、离开时其他所有者的析构次序、循环中空值的延续、右侧移走空值与泛型载荷，以及移出后再用、借用形参、部分分支移走的拒绝。

## 本地实测

macOS arm64，LLVM 21.1.8。

| 检查 | 结果 |
|---|---|
| `native_cli elvis_named_exit` | 5 通过 |
| 131 个探针：构造与析构计数、`leaks`、`MallocScribble` | 每个对象恰好析构一次、无泄漏（右侧是 `error(...)` 的一例按设计中止）；其余为结构化拒绝 |
| `native_cli`（`elvis`、`narrowed`、`nullable`、`inout`、`swap`、`replace`、`conditional` 等过滤，1384/1386/1387 合并后的代码） | 首轮 458 通过，3 个新用例因测试源码或期望次序写错失败；修正后本组新用例 14 例全过 |
| `lang-codegen --lib`（`elvis`、`refine`、`inout`、`element_swap`、`nullable`、`narrowed` 过滤） | 876 通过 |
| clippy（lang-codegen、lang-cli，`--all-targets -D warnings`） | 通过 |

# SPEC-1383：`Result` 的函数值载荷

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `Result<() -> Int, E>`、`Result<move () -> Int, E>` 的构造、`?` 或 `m.success()` 时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | SPEC-1382 |
| 所属 Phase | 2、4 |
| 路线图 | [N08](../../roadmap/by-stage.md) |
| 规范 | [Guide 07](../../guide/07-calls-lambdas-closures.md)、[Guide 09](../../guide/09-nullability-errors.md)；[ADR-0009](../../adr/accepted/0009-concrete-closure-internal-abi.md)、[ADR-0034](../../adr/accepted/0034-refine-closures-and-callable-views.md) §4；不改语言语义 |

## 目标与边界

- 闭包与顶层函数引用可以作为 `Ok`、`Err` 的载荷，后缀 `?` 两侧都能传播。
- `when` 分支里可直接调用 `m.success(args)`，也可把 `m.success` 借给函数形参；载荷留在 `Result` 中，不移出。
- 整个 `Result` 可以移动、返回、存入字段或容器。捕获的资源随载荷析构恰好一次。

### 表示

载荷槽位直接保存具体闭包，不分配、不做类型擦除，与 ADR-0009、ADR-0034 §4 一致。因此一次编译中，流入同一函数类型载荷的函数值必须布局一致：捕获类型与顺序相同，或者都没有捕获。构建前先扫描所有可达的 `Ok`、`Err` 构造定下唯一布局；出现第二种布局时不登记，编译被拒绝，不会按错误的布局读取。

### 显式边界（未纳入本片）

- 同一函数类型的载荷出现两种布局时报 `UnsupportedNode`。放开它需要类型擦除，须另立 ADR。
- 借用捕获的闭包不能存入 `Result`，沿用 `L0137`。
- `View` 载荷不支持，报 `L0162`、`L0163`。
- 自定义枚举、class 字段与容器元素里的函数值不在本片。
- 闭包捕获 `Box` 并读取其内容（`move { b.value.x }`）仍无法编译，与是否存入 `Result` 无关。
- 函数值传给泛型函数的 `own x: T` 形参仍无法编译，同样与 `Result` 无关。
- `when` 分支内 `val g = m.success` 后继续使用 `g`，以及 `Ok(if (c) { move { a } } else { move { b } })` 这类只在部分分支移走来源的写法，仍报所有权 deferred。资源 class 载荷也是如此，属于 E2、E3。

## 验收

本机 macOS arm64 实测，单文件与项目两种入口。

- `native_cli result_function_payload`（5 例）：
  - 就地多次调用、未调用、借用的 `Result`、整体连续移动、嵌套 `Result`、存入字段与列表，捕获的资源都恰好析构一次。
  - `?` 的成功侧、错误侧与循环内传播：闭包、局部资源与错误值各清理一次。
  - 捕获 `String`、`List`、`Rc`、资源 class；多个参数、`Unit` 返回；函数引用、无捕获 lambda、先绑定的闭包与工厂返回的闭包。
  - 载荷可借给具名函数的函数形参，也可在实参里再用 `?` 提前退出。
- 相邻负例：移动后使用报 `L0131`，借用捕获逃逸报 `L0137`，同一函数类型出现两种布局报 `UnsupportedNode`。
- `native_cli result_payload_composition` 原先断言函数载荷报 `L0165`，改为断言 `View` 载荷报 `L0162`、`L0163`。
- `kovenc` 目前只有一个优化级别，没有可对照的第二档。

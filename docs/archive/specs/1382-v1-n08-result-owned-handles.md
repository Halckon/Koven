# SPEC-1382：`Result` 传播 `Box` 与 `Rc`，并就地读取别处持有的 `Box`

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `Result<Box<P>, E>`、`Result<Rc<T>, E>` 的 `?`，或 `h.item.value` 时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-batch27` |
| 所属 Phase | 2、4 |
| 路线图 | [N08](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md)；不改语言语义 |

## 目标与边界

- 后缀 `?` 接受 `Box<P>` 与 `Rc<T>` 载荷，成功侧与错误侧都可以。传播移动的是句柄：`Rc` 计数不变，`Box` 的堆内容不移动。
- 读取别处持有的 `Box`：对象字段、枚举载荷、`Result` 载荷、判空后的 `Box<P>?`。`b.value.x` 可读，`b.value` 可作只读实参。此前只有直接绑定的 `Box` 可读。
- value class 字段里的 `Rc`、`Box`（`v.r.value.n`、`w.b.value.x`）与容器元素里的 `Rc`（`xs[0].value.n`、`xs[0].r.value.n`）可以就地读取、`share()` 与作只读实参。只借用句柄所在的位置，不移出、不改计数。

### 裁定

`Result` 的载荷收口范围是 `Box`、`Rc` 与函数值。`View` 载荷不支持：它是借用，存入 `Result` 会让借用逃出来源的生命周期。函数载荷由 SPEC-1383 交付。

### 显式边界（未纳入本片）

- 列表元素里的 `Box`（`xs[0].value.x`）仍报 `L0136`：前端把它当作移出元素，需要 E3 的元素 place 投影。
- 枚举载荷的 `borrow val b = e.b`、`Box` 载荷内普通 class 字段的再下一层（`b.value.d.n`）仍无法编译。后者与 `Result` 无关，直接绑定的 `Box` 也是如此。
- 泛型函数内 `Result<T, E>` 的 `?` 由 SPEC-1385 交付。

## 验收

基点提交 `6e4efc806`，合入 `feature/v1-batch27` 后在本机 macOS arm64 实测，单文件与项目两种入口。

- `native_cli result_closed_payload`、`result_payload_composition`（22 例通过）：
  - `Box`：连续传播两次，成功侧与错误侧的内容各析构一次。
  - `Rc`：传播前后计数不变。原句柄释放后，由 `Err` 独自持有目标；目标在最后一个句柄释放时析构一次。
  - 对象字段、枚举载荷、`Result` 载荷与判空后的 `Box` 可就地读取和借出。
- `native_cli shared_handle_places`（2 例）：value class 字段与容器元素中的句柄，含循环条件与下标表达式。
- 相邻负例：移走 `v` 后读取 `v.r.value.n` 报 `L0131`；`xs[0].value.x`（`Box`）报 `L0136`。
- `kovenc` 目前只有一个优化级别，没有可对照的第二档。

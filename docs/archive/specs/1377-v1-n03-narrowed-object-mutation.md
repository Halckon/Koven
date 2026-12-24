# SPEC-1377：判空后原地改写对象

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `x: T?` 判空后的 `x.f = v`、`x.inout方法()`，或 `h.p.inout方法()` 时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-batch26` |
| 所属 Phase | 4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md)；不改语言语义，前端早已接受这些写法 |

## 目标与边界

- 自有的可空 `var` 判空后，可以给字段赋值（含 `+=` 等）、经多级字段赋值、调用 `inout` 方法，也可以改写它字段里的容器。
- 改写后仍按非空读取；循环体内、`when` 分支内、`while (x != null)` 内同样可用。
- 对字段里的对象调用 `inout` 方法：`h.p.bump()`、`this.h.p.bump()`。此前非空对象也不支持。

实现沿用 [SPEC-1368](1368-v1-n03-narrowed-container-mutation.md)：独占借用时取出载荷，归还借用后装回并重新取得判空视图。

### 显式边界（未纳入本片）

- 把判空后的值传给 `inout T` 形参，前端以 `L0084` 拒绝。
- 对容器元素直接调用 `inout` 方法不在本片。

## 验收

`native_cli narrowed_object_mutation`（4 例）：改写可见性、资源字段替换的析构次数、循环与提前离开、字段对象上的 `inout` 方法。

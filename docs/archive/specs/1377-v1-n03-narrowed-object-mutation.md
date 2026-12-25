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

## 本地实测

macOS arm64，LLVM 21.1.8；1365–1369 与 1375–1379 并入 Guide v0.100 主干后一起运行，只选相关用例，其余交给 PR 的 CI。

| 检查 | 结果 |
|---|---|
| `lang-cli` 定向：`conditional_ownership_cli` 全部；`native_cli` 的判空、汇合临时值、元素、字段读取用例 | 13 过；142 过，0 败（其中 1 条锁定旧限制的断言改为正例后复跑通过） |
| `lang-codegen` 定向：`refine_subset_tests`、`nullable_when` | 393 过，0 败 |
| `lang-frontend` 定向：元素读取、析构规划、字段读取 | 573 过，0 败 |
| 合流前后二进制对照 826 个程序 | 523 个输出一致，6 个由拒绝变为可用，无回归 |
| 三个 crate 的 clippy | 通过 |

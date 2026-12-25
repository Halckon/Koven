# SPEC-1369：Elvis 只读回退与可空借用实参

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `a?.x ?: f(b)` 一类回退、或把非空/可空的位置借给 `T?` 形参时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-batch26` |
| 所属 Phase | 4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md)；不改语言语义，前端早已接受这些写法 |

## 目标与边界

- 可按值复制的 Elvis 结果，右侧只要只读取而不改写、不移走、不提前离开，就可以使用：名字、字段、下标、`.size`、运算、比较、插值，以及只借用或按值复制实参的调用与构造。此前右侧只接受少数固定写法。
- 借用形参 `T?` 可以接收非空的 `T` 位置，也可以接收可空位置本身；`T` 为 `String`、`List`、`MutableList`、`Array` 与普通类。两种写法都只借用，调用后来源仍可读取。
- `调用()?.size` 可以读取，临时容器在读取后析构一次。

### 显式边界（未纳入本片）

- 右侧含 `inout` 或 `own` 实参时仍无法编译，由测试锁定。
- 把非空的 `Map` 传给 `Map<K, V>?` 形参，仍无法编译。

## 验收

`native_cli` 的 `elvis_read_only_fallback`（4 例）与 `nullable_borrow_argument`（2 例）；`nullable_elvis` 中「调用只借用对象」由拒绝改为正例，`inout` 与 `own` 两例仍断言拒绝。

## 本地实测

macOS arm64，LLVM 21.1.8；1365–1369 与 1375–1379 并入 Guide v0.100 主干后一起运行，只选相关用例，其余交给 PR 的 CI。

| 检查 | 结果 |
|---|---|
| `lang-cli` 定向：`conditional_ownership_cli` 全部；`native_cli` 的判空、汇合临时值、元素、字段读取用例 | 13 过；142 过，0 败（其中 1 条锁定旧限制的断言改为正例后复跑通过） |
| `lang-codegen` 定向：`refine_subset_tests`、`nullable_when` | 393 过，0 败 |
| `lang-frontend` 定向：元素读取、析构规划、字段读取 | 573 过，0 败 |
| 合流前后二进制对照 826 个程序 | 523 个输出一致，6 个由拒绝变为可用，无回归 |
| 三个 crate 的 clippy | 通过 |

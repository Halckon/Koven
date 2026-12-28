# SPEC-1430：复合赋值作 lambda 的尾 expression

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `xs.forEach { t += it }` 这类回调时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `d303752a4` |
| 所属 Phase | 2 |
| 路线图 | [N04、S3](../../roadmap/by-stage.md) |
| 规范 | [Guide 04](../../guide/04-expressions-operators.md)、[Guide 07 Lambda literal](../../guide/07-calls-lambdas-closures.md#lambda-literal)；不改语言语义 |

赋值的结果是 `Unit`。普通赋值早已如此，复合赋值却没有发布结果类型，因此放在 lambda 尾部时报 `L0165`，只能在后面补一条语句。

## 目标与边界

- `+=`、`-=`、`*=`、`/=`、`%=` 用于数值目标时，表达式类型为 `Unit`，可作 `forEach`、`map` 等回调及 `() -> Unit` 函数值的尾 expression，也可作分支尾部。
- 其余规则不变：操作数类型不符或回调需要非 `Unit` 结果时报 `L0084`，给只读捕获赋值报 `L0134`。

### 显式边界

- `String +=` 仍报 `L0165`。
- 回调内写捕获对象的字段或容器元素（`c.n += it`）仍报 `L0135`：捕获到的对象不可变，与是否复合赋值无关。

## 验收

`callback_compound_assignment`（两个原生入口）覆盖五种运算符、`Long` 与 `Double` 目标，以及 `map`、`fold` 与分支尾部；前端 `compound_assignment_matches_plain_assignment` 核对结果类型。

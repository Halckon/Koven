# SPEC-1319：`?` 传播任意闭合自有载荷

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `expr?` 的成功与错误载荷类型准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@769de5c30` |
| 所属 Phase | 2、4 |
| 路线图 | [N08](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md)（保持 `v0.99`，不升级版本） |

## 目标与边界

[Guide 09](../../guide/09-nullability-errors.md) 对 `Result<U, E>` 的载荷类型没有限制，原前端按类型逐项列举。本片把以下闭合自有类型统一纳入成功侧与错误侧：

- 内建标量之外的 `IntRange`、`LongRange` 与 `String?`；
- `Array`、`List`、`MutableList`、`Map`、`MutableMap`；
- 闭合泛型或非泛型的普通类、值类与枚举；
- 上述类型的 `T?`；
- 成功侧 `Unit?` 与名义错误类型组合。

传播只移动整个载荷，MoveOnly 载荷在两条边各析构一次。

### 显式边界（未纳入本片）

- 函数、View、`Box`、`Rc` 与线程句柄载荷仍报 `L0165`。
- 错误载荷为闭合泛型值类时，传播后在 `when` 中读取 `r.error.field` 仍为 `UnsupportedNode`。

## 验收

- `result_closed_payload`：成功侧与错误侧双入口用例，核对清理顺序与析构次数。
- `nullable_result_propagation`：`Unit?` 成功值与 owned、Copyable 名义错误的组合。
- `result_payload_composition::result_propagation_still_rejects_function_and_shared_payloads`：函数与 `Rc` 载荷仍报 `L0165`。该用例取代原先断言 `Result<Int?, Int>` 与嵌套 `Result` 报错的用例，二者现可编译运行。

## 本地实测

macOS arm64，LLVM 21.1.8。

| 验收项 | 目标与过滤器 | 实测结果 |
|---|---|---|
| 双入口回归 | `native_cli result_closed_payload` | 2 passed，覆盖 9 种载荷 |
| 双入口回归 | `native_cli result_payload_composition` | 全部通过 |

合流批次的全量结果见 [SPEC-1322](1322-v1-n03-nullable-inline-boundaries.md)。

## 未运行项

- Linux、ASan/LSan 与 `leaks` 由合并候选 CI 或后续复核覆盖，本机未运行。

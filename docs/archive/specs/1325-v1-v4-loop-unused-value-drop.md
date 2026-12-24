# SPEC-1325：循环前已不再使用的值只析构一次

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对循环体内分支出口的析构规划时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@affb84443` |
| 所属 Phase | 3 |
| 路线图 | [V4](../../roadmap/by-stage.md) |
| 规范 | [Guide 10](../../guide/10-ownership-borrowing-drop.md)（保持 `v0.99`，不升级版本） |

## 目标与边界

随机门禁（SPEC-1350）放开生成域后找到的 `main` 原有缺陷。外层值在进入循环前已不再使用时（例如只在 `if` 的另一支使用），循环体内的 `if`、`when` 或 Elvis 分支出口把它当作不再存活而登记析构，`LoopExit` 又登记一次，后端以内部错误结束。

在最内层循环之前声明、循环内从未出现的值，现在不在循环体的分支出口、内层循环出口或内层 `for` 的 `break` 处析构，统一由该循环的 `LoopExit` 或离开循环的转移析构一次。循环内出现过的值沿用原有规划。

### 显式边界（未纳入本片）

- 外层 `var` 在循环内先重新赋值再使用时，循环头不存活但循环内出现过，仍会重复登记析构并以内部错误结束（`main` 既有）。
- 一支遍历容器、另一支是没有出口的 `loop {}` 时，仍以内部错误结束。

## 验收

`native_cli narrowing_after_exit` 的 `values_unused_by_a_loop_are_dropped_once_when_it_ends`（`loop`、嵌套 `for`、`continue`、`return` 与 `deinit` 次数）和 `breaking_an_inner_for_keeps_outer_values_for_the_enclosing_exit`（内层 `for` 的 `break`）。

## 本地实测

macOS arm64，LLVM 21.1.8。

@@RESULT@@

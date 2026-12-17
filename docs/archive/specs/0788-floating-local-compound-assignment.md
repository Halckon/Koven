# SPEC-0788：浮点局部变量的复合赋值

> **性质**：交付合同及验收账本 · **状态**：done · **读取时机**：维护具名局部 Float/Double 的复合赋值 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 当前基点 | `7b64c4074ba9718aa4089781689e7e1c05768147` |
| 所属 Phase | 2、4，沿用既有可变性与退出事实 |
| 路线图 | [N01、N05](../../roadmap/by-stage.md#p2-补齐现有-guide-能力) |
| 前置 Spec | [SPEC-0392](../../specs/active/0392-compiler-layered-review.md) |
| 语言规范 | [Guide 04](../../guide/04-expressions-operators.md) |

## 合同

在 statement 位置，类型检查对具名局部 Float/Double 变量和同型右操作数发布复合赋值事实。
目标的声明与使用须位于同一函数或 lambda。
Refine 核对目标、实参、运算符与类型四项，先快照局部值，再求值右操作数，最后按目标位宽执行 IEEE
运算并写回。若右操作数终止当前 callable，则结束该路径。整型沿用既有 checked 运算。
字段、参数和容器目标仍分别遵循各自准入。

## 验收

| 验收项 | 实际结果 |
|---|---|
| 固定 Linux 基线 | 原 `local-compound` 和 `return-prefix` 的两个入口均报 L0165。整数右侧重赋值对照通过。 |
| 当前固定 Linux 候选 | 三项定向原生覆盖位宽、NaN、正无穷、终止右侧及右侧重赋值。原样两入口运行通过，整数对照的 stdout 与基线相同。前端拒例核对外层捕获报 L0165，同一 lambda 的局部变量通过。 |
| 正式 CI | 同次双宿主待验。 |

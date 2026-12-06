# SPEC-0784：Result 构造成功字段接收裸 Unit

> **性质**：交付合同及验收账本 · **状态**：in-progress · **读取时机**：维护 `Result<Unit?, String>` 的 Ok 构造 · **唯一真源**：本片范围及验收回执

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 合流基点 | `22113d3b11f0b07a76272ce9fea540a75d9358f0` |
| 所属 Phase | 4，消费 Phase 2 已确定的参数与实参类型 |
| 路线图 | [N08](../../roadmap/by-stage.md#p2-补齐现有-guide-能力) |
| 前置 Spec | [SPEC-0778](0778-unit-nullable-storage.md)、[SPEC-0781](0781-nullable-unit-result-success.md) |
| 语言规范 | [Guide 09](../../guide/09-nullability-errors.md) |

## 合同

可信内建 `Result<Unit?, String>` 的成功字段接收被定型为裸 `Unit` 的表达式。构造沿用现有实参求值次序，
仅在字段交付需要时按 SPEC-0778 物化 Unit，经现有可空适配交付存在位。已提供的 `Unit?` 实参继续走原路径。
旁路的 Err 保留原 String 与既有退出清理。

## 验收

| 验收项 | 实际结果 |
|---|---|
| 原样基线 | 原输入 SHA-256 为 `11390fbe8f3ccb7af6d5c70ccfab580c3975568feb0c6aa8e7ca6e734e1733bb`。合流前固定 Linux 两入口通过类型检查，原生均报 MissingFact。 |
| 历史 macOS | 两入口原样运行输出精确匹配 `source\npresent\nleft failed\n`，核对成功实参只执行一次及原错误转交。 |
| 当前固定 Linux | 3 项定向原生通过。原样源码在两入口通过 check，run 由 MissingFact 转为退出 0，stdout 逐字节匹配历史预期，stderr 为空。 |
| 正式 CI | 正式双宿主 CI 待验。 |

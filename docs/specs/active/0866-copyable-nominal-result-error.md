# SPEC-0866：Result 传播 Copyable 名义错误值

> **性质**：交付合同及验收账本 · **状态**：in-progress · **读取时机**：维护 `Result<Int, E>` 的值类错误载荷 · **唯一真源**：本片范围及验收回执

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 当前基点 | `2543eaf9eb93b78a61710312980f6c7326643570` |
| 所属 Phase | 4，消费既有 Phase 2 后缀描述符和 Phase 3 退出事实 |
| 路线图 | [N08](../../roadmap/by-stage.md#p2-补齐现有-guide-能力) |
| 前置 Spec | [SPEC-0862](0862-result-propagation-native.md)、[SPEC-0867](0867-result-propagation-payloads.md) |
| 语言规范 | [Guide 09](../../guide/09-nullability-errors.md#resultt-e-与-postfix-) |

## 合同

Refine 为宿主授权的 `Result<Int, E>` 接纳可内联且支持现有值类布局的非泛型 Copyable `E`。
只按活动 Err 的声明字段接纳与类型实参相同的载荷。已定型的不同名义错误继续匹配 L0084。
同载体失败边交付原载体。异载体失败边从已核对的活动 Err 取得准确的 Copyable 错误值，包装到目的 Err，
沿现有退出事实清理局部值。成功边继续以 Int 为载荷。

## 验收

| 验收项 | 实际结果 |
|---|---|
| 历史 macOS | 同源测试覆盖 Int 和 String 成功值，值类错误和两层 Copyable 枚举错误。八次两入口原生结果匹配预期。 |
| 当前固定 Linux 基线 | 原 `Result<Int, Problem>` 与可空 String 跨载体对照在两入口通过 check，原生报 UnsupportedNode。原 String 成功载体和嵌套 Copyable 枚举错误通过。同形异名错误报告 L0084。 |
| 当前固定 Linux 候选 | 定向原生通过。原值类错误和可空 String 跨载体对照的两入口原生转为通过。String 和嵌套枚举对照的 stdout 与基线匹配。同形异名错误仍报 L0084，可空值类错误的传播报 L0165。 |
| 正式 CI | 同次双宿主待验。 |

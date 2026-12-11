# SPEC-0840：顺序迭代元素直接 String 字段的同步共享实参

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：维护顺序容器元素的只读字段调用 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4 |
| 前置 Spec | [SPEC-0838](0838-result-success-sequential-iteration.md) |
| 路线图 | [N08](../../roadmap/by-stage.md#p2-补齐现有-guide-能力) |
| 语言规范 | [Guide 12 source loan、退出清理与冲突](../../guide/12-collections-destructuring.md#source-loan退出清理与冲突) |

来自既有顺序 provider 的具名借用元素为非泛型 MoveOnly 值类时，
Phase 4 凭调用、实参、元素根和单段 String 字段身份核对唯一同步共享借用事实。
使用既有字段投影与共享调用 loan，调用结束后归还字段借用，循环继续使用原有清理动作。

定向验证括号、重复读取、提前返回、正常耗尽和容器元素逆序析构。
保留原样 `config_parse` 回放，另用只将循环体输出改为 `println(entry.key)` 的等源对照观察四项读取。

## 本地双宿主回执

macOS arm64 和固定 Linux x86_64 各通过 5 项顺序 Result 定向原生测试。
两个入口的单独字段读取对照精确输出原数据的四个键、计数和两条原错误。
原样 `config_parse` 通过前端检查，原生执行仍报 `UnsupportedNode`。
后续借用 MoveOnly 枚举 `when(this)` 见 [SPEC-0838](0838-result-success-sequential-iteration.md#本地双宿主回执)。
正式候选 CI 与 sanitizer 待验。

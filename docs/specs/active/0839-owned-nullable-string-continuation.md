# SPEC-0839：自有可空 String 经判空早退后的继续读取

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：维护判空后的 String 共享读取 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4 |
| 前置 Spec | [SPEC-0663](0663-text-checked-plus-collision.md) |
| 路线图 | [N03](../../roadmap/by-stage.md#p2-补齐现有-guide-能力) |
| 语言规范 | [Guide 09](../../guide/09-nullability-errors.md) |

Phase 4 消费前端在 `if` 后发布的具体非空使用事实。唯一继续分支携带
自有具名 String 槽的共享非空证明，沿既有 Rc 合流路径传入后续读取。
各分支仍按共同证明交汇。改写、消费和析构继续使用原有 loan 结束路径。可空 owner 被取出时，
先结束同一根的其他活跃证明，再消费本次选中的证明。

定向验证直接可空 String 及从活动 Result.Ok 分支取出 `checkedPlus` 结果的情形。
覆盖 null 提前返回、有效值拼接、Err 提前返回及局部析构顺序。
使用原 `text_log_summary` 的 `parseColumns` 函数体派生对照，另回放未改的原程序。

## 本地双宿主回执

macOS arm64 和固定 Linux x86_64 各通过 10 项定向原生测试。
两入口的 `parseColumns` 派生对照输出原有效行与 `total: 12`。
两次判空后直接返回的最小对照，在第一次候选的 macOS 两入口均报
`InvalidModel`，修订后两宿主的两入口均输出 `keep!`。
原样 `text_log_summary` 通过前端检查，原生执行仍报 `UnsupportedNode`。
正式候选 CI 与 sanitizer 待验。

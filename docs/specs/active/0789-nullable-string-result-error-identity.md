# SPEC-0789：可空 String 的 Result 传播沿用既有错误准入

> **性质**：交付合同及验收账本 · **状态**：in-progress · **读取时机**：维护 `Result<String?, E>` 后缀传播 · **唯一真源**：本片范围及验收回执

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 历史基点 | `03a46db77a44bcb765d3cfd3ed1103673f8bc9c0` 的 v1 合流候选 |
| 当前基点 | `2a251c1e86dc39c47c7be940ba6547763cb00eb0` 的 v1 合流树 |
| 所属 Phase | 2，经既有 Phase 3、4 和原生入口核验 |
| 路线图 | [N08](../../roadmap/by-stage.md#p2-补齐现有-guide-能力) |
| 前置 Spec | [SPEC-0785](0785-nullable-string-result-success.md) |
| 语言规范 | [Guide 09](../../guide/09-nullability-errors.md#resultt-e-与-postfix-) |

## 合同

N08 专用描述符允许 `String?` 作成功类型，并继续按既有规则验证精确错误身份和受支持的错误类型。
原 lowering 在成功边转移完整的可空字符串表示，同载体的失败边返回原载体，异载体的失败边转移原错误。
精确布局继续由 Phase 4 验证。可空 Unit 成功值分别按 [SPEC-0781](0781-nullable-unit-result-success.md)
和 [SPEC-0797](0797-copyable-nullable-unit-result.md) 接受 String 和 Int 错误。

Guide 13 的 `stdin.readLine` 同样使用 `String?` 作成功载荷。这里使用本地名义错误，L6 公共 I/O
仍按其合同验收。原样 config_parse、expr_eval 及 text_log_summary 保留各自既有任务边界。

## 验收

| 验收项 | 实际结果 |
|---|---|
| 冻结 Mac 基线 | 无后缀的名义错误载体可原生构造和析构；名义错误同载体和异载体、Int 错误异载体的后缀传播均报 L0165。30 条回执 SHA-256 为 `bce6c9fb9ee9800e7bee25ec4cca80dcae2c2b015a53d7aebcbe424120f828f2`。 |
| Phase 2、3 | 在动态名义用例查询两个后缀描述符，成功载荷均为 MoveOnly `String?`，源与目标的错误均为同一名义 TypeId。各退出点仅登记原作用域 Guard。事实回执 SHA-256 为 `b99dcee6ec0db7e9f1453a40a7c9edb7712cc36e575fff7ab3cb66dc50f79be1`。 |
| 历史 macOS 原生 | `nullable_string_result_propagation_preserves_nominal_owned_errors` 两入口通过，核对空成功、动态字符串成功、具名原错误、同载体和异载体及每个 Guard 一次析构。原错误对象在析构中输出其动态字段，析构只发生一次。另以 Int 错误覆盖 MoveOnly 源载体到 Copyable 目标载体的转移。 |
| 边界 | 同形的不同名义错误仍报 L0084。可空 Unit 与名义错误组合保持 L0165。30 条候选回执 SHA-256 为 `d15b21664fb9a128a20f5d4734198c6f49c3b19f09fce72d88c87fc7079eb3d8`。 |
| 固定 Linux | 联合候选的两个原生回归均通过。使用同一源码的单文件及项目入口复验成功的可空 String 三态、同载体与异载体、原名义资源及原 Int 错误。同形异错误继续报 L0084，可空 Unit 与名义错误继续报 L0165。 |
| 历史原生布局边界 | 同形错误按精确身份判断。`Result<String?, SmallError>` 传播到 `Result<Int, SmallError>` 的值类错误对照通过两入口类型检查，目标 Copyable 载体在 Phase 4 报 UnsupportedNode。 |
| 后续值类布局 | [SPEC-0610](0610-copyable-nominal-result-error.md) 后，相同 `SmallError` 的双入口跨载体对照通过。 |
| 正式 CI | 正式双宿主 CI 待验。 |

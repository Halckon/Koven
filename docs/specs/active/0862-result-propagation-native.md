# SPEC-0862：N08 的 Result 后缀传播

> **性质**：实施合同与验收账本 · **状态**：in-progress · **读取时机**：维护内建 Result 的 `?` 和提前返回时 · **唯一真源**：本片的实现与验收边界

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 基点 | `9ffb63d766cabfa755d38098b565d8d33eedc2f5` 上的联合候选树 `0f52a94398a6399cf455166ad5b6441948d51da7`（未提交的本地候选树，无法直接检出；本账本随交付提交 [`45168d116c`](https://github.com/Halckon/Koven/commit/45168d116c946173f0298fb7a85c1c28bec4a5f2) 入库） |
| 路线图 | [N08](../../roadmap/by-stage.md) |
| 所属 Phase | 2 类型描述符、3 消费及退出清理、4 原生 lowering |
| 前置 Spec | [SPEC-0349](../../archive/specs/0349-builtin-result-and-check.md) |
| 语言规范 | [Guide 09](../../guide/09-nullability-errors.md#resultt-e-与-postfix-) |

## 当前切片

从原 SPEC-0568、0862、0598 与 0613 迁入类型诊断、同型返回和异型错误转移。仅对可信内建
`Result` 发布操作数、载体和 case 字段身份。已定型的非法操作数诊断为 L0085，最近 callable 的
返回契约或精确错误类型不匹配诊断为 L0084，均指向 `?`。同型 Err 直接交还原载体，异载体按
已启用的 Guide v0.49 规则转移原错误值到目标 Err。成功边读取 Copyable 活动字段或消费 MoveOnly
活动字段。活动标签的 consuming projection 由 verifier 核对对应 owner 和分支证据。

原生覆盖目标是 Int 和 String 的同型和异型传播、有限已支持的名义错误、已有布局的目标容器、
非泛型自有枚举成功载荷及普通 while 中的提前返回。分支使用此 postfix 自身的普通 return
析构表，Err 继承出口写回，Ok 保留续流。正在求值的其他拥有值和借用，以及具名容器的活动
迭代借用，仍需后续交接。通过 `is Result.Ok` 等分支已缩窄成枚举变体的操作数
在当前实现仍缺传播描述符。

## 验收

- 历史候选的两入口见证覆盖 operand 只求值一次、成功值、不同载体原错误值、最近 lambda
  的返回及逆序析构。跨载体 String 逐分配追踪验证了拥有值转移。SPEC-0640 与 0686 的
  既有证据覆盖普通 while 的退出清理及递归 Box 枚举载荷。
- macOS arm64 的 12 项 frontend 测试，通过了 Phase 2 诊断、退出写回及既有内建环境回归。
  macOS arm64 与固定 Linux x86_64 各通过 12 项 CLI 原生回归和 1 项递归 Box 枚举载荷回归。
- 原 `p16_result_q` 的两个宿主、两个入口通过公开检查和运行，stdout 为 `question\n`。
  原 `config_parse` 两入口均通过类型检查，首次运行失败是 Phase 4 `UnsupportedNode`。
  原 `expr_eval` 的 `?` 型别阻塞解除后，仍有四处 `Box.value` 类型未解析。两份程序
  仍登记为未实现，保留原源码、输出及剩余路线图依赖。正式双宿主 CI 待验。

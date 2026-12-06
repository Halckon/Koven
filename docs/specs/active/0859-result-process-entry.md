# SPEC-0859：L21 的 String 错误 Result 进程入口

> **性质**：实施合同与验收账本 · **状态**：in-progress · **读取时机**：核对 built-in Result 的原生入口与退出状态时 · **唯一真源**：本片的范围与验证

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 迁移基点 | `9ffb63d766cabfa755d38098b565d8d33eedc2f5` |
| 所属 Phase | 2 的标准类型事实、4 的入口返回值与 5 的 wrapper |
| 路线图 | [L21](../../roadmap/by-stage.md#p4-文本与-io) |
| 前置 Spec | [SPEC-0858](0858-unit-result-carrier.md) |
| 语言规范 | [Guide 13](../../guide/13-program-runtime-standard-library.md#conventional-main) |

## 实现范围

单文件 conventional 和项目 selector 共用进程形状判定，保留本地候选、可见性及冲突规则。前端验证标准
`Result` 声明、精确 Unit 成功类型及 Display 见证。普通及常量原生入口支持内建 String 错误，
接受原有零参数或借用 `Array<String>` 形状。显式单文件入口继续使用零参数合同。

wrapper 调用原 Koven 函数。成功退出 0。失败只在已判定的 Err 分支读取 String 字节，向 stderr 写出
`error: `、正文和换行，随后析构原 carrier，退出 1。失败报告期间暂时忽略 SIGPIPE，报告结束后恢复
原处理器。argv 申请和清理继续沿用原 wrapper。

## 验收与边界

- 与迁移基点同源码的 macOS CLI 在两入口均通过合法 Ok/Err `check`，旧入口形状判定拒绝两入口的
  原生构建。20 条检查与构建记录分别观察普通 Unit main、两条 Result main 及两种 carrier。
- 初版的 macOS 定向证据覆盖真实 UTF-8/NUL、显式入口、argv 两路径和对已构建程序的 stderr 断管。
  迁移候选聚焦 String，保留同源单文件和项目成功返回、错误返回、argv、断管及非法签名定向用例。
- 同主干与 SPEC-0731 的 macOS 组合重新编译 CLI，`native_cli` 的 `process_result` 三项定向测试
  全部通过，覆盖两入口成功、argv 与 owned Err、已构建程序的 stderr 断管及入口形状拒绝。日志 SHA-256 为
  `d08680265f7b6a45330038740802a55fd8ffacd3f177e1c12b56ca557f29cfb5`。
- 其他 Display 见证、原始 z10 的值位置 `Ok(Unit)`、显式同名候选调整及 E3 prepared 入口的
  Result 返回由各自后续切片覆盖。
- 正式双宿主 CI 待验。

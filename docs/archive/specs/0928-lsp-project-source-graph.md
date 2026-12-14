# SPEC-0928：编辑器消费本地模块源码图

> **性质**：交付合同和验收账本 · **状态**：done · **读取时机**：接入多模块编辑器会话时 · **唯一真源**：本切片

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | LSP 工具层，复用 Phase 2 名称与类型分析 |
| 前置 Spec | SPEC-0957；[本地源码模块决策](../../adr/accepted/0046-local-source-modules.md) |
| 生态归属 | [M3 单项目多模块](../../development/ecosystem/M3.md)，阶段 3A |

## 客户端接入

1. 选择要分析的应用或库，执行 `kovenc source-set --project <成员的 project.toml> --graph`。
2. 将成功输出的 JSON 对象原样放到 LSP `initialize.params.initializationOptions.koven.sourceGraph`。每个会话对应所选项目及其依赖闭包。同一初始化请求同时配置 `sourceSet` 和 `sourceGraph` 时，服务端返回 InvalidParams。
3. 客户端用图里的 URI 打开、修改和关闭文件。应用与库共同参与分析；关闭文档后恢复图内的基线文本。选中另一个应用或更改依赖后，重新导出图并初始化会话。

## 实施顺序

| 步骤 | 实施与验收 |
|---|---|
| A1 协议输入 | 解析 CLI 图 v1，检查根成员、依赖闭包及源码归属。不同成员可拥有同名 root 与 logicalPath；有歧义的身份须在初始化时拒绝 |
| A2 语义与会话 | 每份用户源码向前端传递所属项目与直接依赖。显式图中更新一份库文件即重新分析消费者，恢复基线后连同诊断一起更新 |
| A3 双进程验收 | 以 report 的真实 CLI 输出初始化语言服务器，断言调用处落到 textkit 的声明；改变库函数的可见性后，应用出现跨项目访问诊断，关闭库文档后该诊断消失 |
| 后续阶段 | 磁盘模式自动跟踪依赖清单及多个应用的客户端切换；M1-S4 用户测试工具就绪后做 CLI 与 IDE 联验 |

## 验收记录

- 在阶段 3A 实施前，report 的真实图输入可完成初始化，stdio 查询 report.main 中的 message() 返回 null。
- macOS 上，LSP 301 项单元测试与 2 项 stdio 测试通过。两项既有 stdio 在一次运行中触发 10 秒超时，最终用原阈值重跑完整套件通过。
- 使用同一 report/textkit 导出分别验证默认和带 `--workspace-manifest` 的语言服务器。两种模式都能从应用跳到库，库 overlay 改为 internal 后消费者在 import 处报 L0149，关闭后恢复。磁盘模式的 save 和清单变更通知也纳入验证。
- 独立复审发现，补全接口实现时可能把间接依赖中无法拼写的参数和返回类型替换为 Any 与 Unit。回归验证仅在调用方能够拼写完整 override 签名时提供该修改。

## 分支验收

[PR #832](https://github.com/Halckon/Koven/pull/832) 的实现提交 `b493f352f` 已通过 [Ubuntu 与 macOS 双宿主 CI](https://github.com/Halckon/Koven/actions/runs/49161964303)。本片按上述范围结项，具体编辑器客户端与多模块用户测试联验仍由 [M3](../../development/ecosystem/M3.md) 追踪。

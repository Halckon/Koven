# SPEC-0936：磁盘工作区发现、热重载与成员切换

> **性质**：交付合同和验收账本 · **状态**：done · **读取时机**：配置多模块工作区会话时 · **唯一真源**：本切片

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | CLI 项目发现、LSP 会话及 Phase 2 的既有访问检查 |
| 前置 Spec | SPEC-0928 |
| 生态归属 | [M3](../../development/ecosystem/M3.md) 阶段 3B |

## 使用与约定

将同一版本的 `lang-lsp` 和 `kovenc` 放到同一目录，以 `lang-lsp --workspace-manifest` 启动。在初始化时使用第一个本地 workspace folder 或 rootUri 指向包含 project.toml 的目录。显式 sourceGraph 和 sourceSet 优先于磁盘发现。

- 打开带依赖的应用项目时，语言服务器执行 `kovenc source-set --project <project.toml> --graph`。普通单项目沿用原有加载方式。
- 打开工作区时，执行 `kovenc source-set --workspace <project.toml> [--member <name>] --graph`。初始化可传 `initializationOptions.koven.member`。默认选根项目，纯聚合根按项目名升序选第一项。
- 切换时发送 `workspace/didChangeConfiguration`。以下为切换到 audit 的 params，传 null 恢复默认选择，省略 member 保留当前选择。

```json
{"settings":{"koven":{"member":"audit"}}}
```

客户端监听根、成员和依赖的 project.toml 及源码，包括项目目录外的路径依赖，并通过 `workspace/didChangeWatchedFiles` 发送变化。服务端重建所选成员的依赖闭包，保留匹配 URI 的未保存文本和文档版本。离开闭包的打开文件转为单文档，关闭文件撤回诊断。清单错误、成员不存在或编译器缺失时显示错误；修复后可重新发送事件。初始化失败允许单文档编辑，运行中发现失败保留上次成功的图。

## 验收

- 旧语言服务器在真实工作区初始化时返回 -32602。新验收使用 [report 和 audit 共享 textkit](../../../crates/lang-cli/tests/fixtures/local-workspace/project.toml)，通过 [stdio 测试](../../../scripts/check_lsp_source_graph.py) 验证定义、切换、未保存修改、失效与恢复。
- 主干安全调用与本地模块整合后，直接依赖允许访问公开字段，间接依赖及 internal 字段分别触发 L0174、L0149。见 [跨项目可见性回归](../../../crates/lang-frontend/tests/local_project_visibility.rs)。
- 本机 301 项 LSP 单测及 2 项既有 stdio 测试通过。真实双进程验证了修改依赖路径后跳转到新文件、热重载保留共享库 overlay、无效选择继续使用原图及 null 恢复默认成员。
- 独立复审发现已离开闭包的文档可能被过期事件覆盖。修复后复验，v7 打开、切出后接受 v8 增量、忽略重复打开及非递增更新，切回后版本仍为 v8，跳转正确。默认单文件协议保留旧版本处理约定。

## 分支验收

[PR #832](https://github.com/Halckon/Koven/pull/832) 的实现提交 `b493f352f` 已通过 [Ubuntu 与 macOS 双宿主 CI](https://github.com/Halckon/Koven/actions/runs/49161964303)。本片按上述范围结项，具体编辑器客户端与多模块用户测试联验仍由 [M3](../../development/ecosystem/M3.md) 追踪。

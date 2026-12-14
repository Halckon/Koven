# SPEC-0957：工作区与本地源码模块

> **性质**：交付合同和验收账本 · **状态**：done · **读取时机**：维护单项目多模块、实现分期与验收时 · **唯一真源**：本切片

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | CLI project、Phase 2 名称和类型检查、Phase 3–5 既有编译管线 |
| 规范与决策 | [Guide 02](../../guide/02-names-files-packages.md#跨文件可见性)、[ADR-0046](../../adr/accepted/0046-local-source-modules.md) |
| 批准依据 | 2026-12-12 用户明确启用；基线为主干 1ad8756c5 |
| 生态归属 | [CORE-V1-M3](../../development/ecosystem/M3.md)，本片交付 CLI 与前端；完整生态联验另有前置 |

## 路线 5 草案评审

| 草案位置 | 基线事实与影响 | 设计处理 |
|---|---|---|
| §4–5 仅有路径依赖 | 从一个应用遍历只能发现依赖方，无法列出另一个应用；把两个应用的 roots 合为一体又会共享 internal | 同一 project.toml 分别声明 workspace.members 与 dependencies；支持纯聚合根及根项目成员 |
| §6 用 @name/root 拼接身份 | 现行 root 接受 @。应用的合法 root 可与库的合成 root 重名 | source key 用项目、root、logical path 三个独立分量 |
| §6 只改顶层 import | 普通限定名能跳过 import；通过返回值访问字段、方法或关联常量另有检查点 | 分别覆盖名称与类型检查，按使用方审核直接边；库自己的实现仍可使用库内声明 |
| §7 在 source-set v1 上加字段 | LSP 严格校验顶层和源码条目的字段；旧消费者会拒绝。自动发现却可能静默忽略依赖 | 单项目保留原 wire，新增显式图输出，编辑器识别尚未接入的图 |
| §7 入口与产物 | 旧入口查询扫描整个 unit；即使依赖函数可见，也不应成为应用 entry；库目录也可能被输出污染 | 入口按所选成员过滤，输出路径守卫覆盖整个闭包 |
| §8、§10 排期 | M3-S3 还依赖 M1-S4；CLI 用例不能证明正式用户测试命令与编辑器联验 | 将 CLI 双应用验收与后续用户测试、IDE、双宿主验收分别记账 |

## 交付顺序与验收

| 阶段 | 输入、产物与并行边界 | 验收 |
|---|---|---|
| 0 规范 | 在主干基线复核设计，启用 Guide v0.82、工具层 ADR 与 Spec | 既有无依赖单项目、聚合根及混合根的合同均可追溯 |
| 1A 项目图 | CLI loader 解析 members 和 dependencies；只发现所选成员的编译闭包 | 钻石、环、同名异址、未知键、物理文件重复、顺序与搬迁、外部路径依赖 |
| 1B 编译边界 | 前端独立于磁盘，以有归属的源和直接边检查 package、顶层与成员可见性 | 同项目 internal 可用；跨项目拒绝；A→B→C 的传递引用和直接边变化可区分 |
| 1C 工具入口 | workspace 成员调度、专用图导出、旧 LSP 模式识别 | `check` 可遍历或限定成员，`run/build` 明确选择一个成员，旧协议结构保持 |
| 2 编译整合 | 汇合 1A/B/C，一个成员、一个闭包、一个 object | 两个应用独立 build/run，共享库只改一处即可看到新结果；库 entry 与库 root 内的新 .ko 输出被拒 |
| 3 编辑器与生态 | [SPEC-0928](0928-lsp-project-source-graph.md) 接入所选项目的源码图及文档 overlay；后续接入清单变更与 M1-S4 | CLI/IDE 诊断、定义与用户测试结果一致，双宿主执行；另记交付证据 |

可运行样例采用 [workspace 根清单](../../../crates/lang-cli/tests/fixtures/local-workspace/project.toml)、[report](../../../crates/lang-cli/tests/fixtures/local-workspace/apps/report/project.toml)、[audit](../../../crates/lang-cli/tests/fixtures/local-workspace/apps/audit/project.toml) 和 [textkit](../../../crates/lang-cli/tests/fixtures/local-workspace/libs/textkit/project.toml)。两个应用分别以 Int 和 Boolean 调用同一公开泛型函数；库通过自己的 internal 函数返回修订文本。在样例根目录执行：

```sh
kovenc check --workspace project.toml
kovenc check --workspace project.toml --member report
kovenc source-set --project apps/report/project.toml --graph
kovenc build --workspace project.toml --member report --entry report.main -o report
kovenc run --workspace project.toml --member audit --entry audit.main
```

## 验收记录

既有本机二进制（SHA-256 `b16d711745a916095b91636b6cacc007a57514b29f25edb5d2435328f304489d`，构建提交未绑定）实测：双 root 项目通过 check；拆成独立 manifest 后，依赖表与聚合表分别报 unknown field。用父项目的多个 roots 拼装时可跨 root 访问 internal。

- 单项目协议的五项既有 source-set 集成测试保持通过。LSP 本机通过 291 项单元测试和 2 项 stdio 测试，含不支持多模块时的初始化与热重载回归。
- 首次独立复审根据两个反例要求修正：聚合检查中，同一逻辑路径的诊断必须能定位到成员；间接依赖包中缺失的 exact endpoint 仍须报 L0148。两项均有回归。
- Guide v0.82 启用前的 16 个 v0.81 归档页面与主干 e259b9b5d 逐页对照，仅调整相对链接。文档治理 41 项测试通过。
- 用户测试命令在工作区或依赖图下明确报项目错误，多模块测试与具体编辑器联验由 M3 继续追踪。
- macOS 前端 8 个定向套件共 406 项通过，覆盖默认包、间接类型推断、继承方法、关联成员以及既有多文件行为。
- CLI 单元 92 项、check 17 项、workspace 3 项通过。真实的 report 和 audit 经 workspace 选择各输出 first；同一库改为 second 后，两个应用的直接构建、执行和 run 结果也通过。项目套件高并发运行时有 5 个既有 while-flow 用例触发 10 秒期限；原阈值下以 3 个测试线程重跑完整 project_cli，60/60 通过，workspace_cli 3/3 通过。重新构建的 CLI 对同一间接包的 missing/present 端点分别报 L0148/L0174。CLI/LSP 全 target Clippy 和 `cargo build --locked -p lang-cli` 通过。

## 分支验收

[PR #832](https://github.com/Halckon/Koven/pull/832) 的实现提交 `b493f352f` 已通过 [Ubuntu 与 macOS 双宿主 CI](https://github.com/Halckon/Koven/actions/runs/49161964303)。本片按上述范围结项，具体编辑器客户端与多模块用户测试联验仍由 [M3](../../development/ecosystem/M3.md) 追踪。

# 依赖与开源复用治理

> **性质**：工程规则 · **状态**：current · **读取时机**：新增、替换、升级依赖或复用外部代码/算法时 · **唯一真源**：本页

先明确所需行为、性能、错误模型、平台和验收，再依次检查标准库、workspace 既有依赖和仓库公共
能力。通用协议、序列化、Unicode、文件遍历、测试支持和目标信息优先评估成熟组件；Koven 语义、
类型/所有权规则、诊断含义和 typed SSA 契约必须由项目掌控。

新增直接依赖前记录：

- **适配度**：是否精确解决当前需求，是否带入未授权能力或大量 glue；
- **兼容性**：edition、MSRV、目标平台、LLVM major 和 feature 组合；
- **维护性**：发布活跃度、API 稳定性、升级/替换边界；
- **供应链与安全**：传递依赖、通告、unsafe、build.rs、过程宏、原生库和下载行为；
- **许可**：组件及传递依赖是否可追溯并与分发方式兼容；
- **成本**：默认 feature、编译时间、体积、运行时开销和平台工具要求；
- **质量属性**：panic、确定性、线程安全、性能和错误模型。

版本由根 manifest 集中管理并由 `Cargo.lock` 固定；禁止通配版本和未固定 branch。只启用实际使用且
已验证的 feature。复制/改编代码必须记录来源、版本/commit、许可证并保留所需 NOTICE。

第三方 API 只有在跨 crate 泄漏、不稳定、含 unsafe/native 或需要统一错误模型时才增加薄 adapter；
单一局部调用不为“以后可替换”创建额外抽象。

## 项目工具的离线依赖

- **SPEC-1418** 直接使用锁中已有的 semver 1.0.28 解析版本与约束，启用已有 toml 1.2.3 的
  display 编码锁图，沿用锁内 toml_writer。标准库没有 SemVer 约束求值或 TOML 编码。
  不增加过程宏。项目自行决定何时保留旧版本和如何诊断冲突。
- **SPEC-1419** 使用 sha2 0.11.1 的流式 API 核验快照。禁用默认 alloc 和 oid。
  新增八个锁定包（含 sha2）。依赖树为 digest、block-buffer、crypto-common、hybrid-array、
  typenum、cfg-if 和 cpufeatures，沿用既有 libc。复用系统 Git 的本地只读对象接口，
  不链接 libgit2，不使用工作树过滤器。需支持 init --object-format 与 cat-file --batch。

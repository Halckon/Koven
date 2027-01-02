# Koven Architecture Decision Records

> **性质**：架构决策索引 · **状态**：current · **读取时机**：变更 workspace、IR、ABI、runtime、目标或长期工具策略时 · **唯一真源**：各 ADR 正文

只读取与当前任务直接相关的 ADR。Accepted 表示决定仍生效，不表示对应功能优先级或当前实现状态。

## Accepted

| 领域 | ADR |
|---|---|
| 治理与 workspace | [0001 ADR 流程](accepted/0001-record-architecture-decisions.md)、[0002 workspace](accepted/0002-bootstrap-workspace-layout.md)、[0042 lang-cli-kernel 成员](accepted/0042-lang-cli-kernel-workspace-member.md)、[0043 lang-codegen-kernel 成员](accepted/0043-lang-codegen-kernel-workspace-member.md)、[0048 lang-frontend-kernel 所有权影子](accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 诊断与 Source | [0003 诊断架构](accepted/0003-diagnostic-architecture.md)、[0004 Span 模型](accepted/0004-source-span-position-model.md)、[0014 机器诊断](accepted/0014-versioned-machine-diagnostics.md) |
| package / tooling | [0005 source root](accepted/0005-package-source-root-mapping.md)、[0013 formatter](accepted/0013-conservative-source-formatting.md)、[0020 compilation unit](accepted/0020-multifile-compilation-unit.md)、[0021 LSP source set](accepted/0021-lsp-explicit-source-set-protocol.md)、[0022 project manifest](accepted/0022-minimal-project-manifest-source-discovery.md) |
| SSA / target / native | [0006 typed SSA](accepted/0006-typed-ssa-block-parameters.md)、[0007 LLVM/target](accepted/0007-llvm-toolchain-and-first-target.md)、[0010 object/linker](accepted/0010-first-native-object-and-linker-contract.md)、[0011 DWARF](accepted/0011-first-dwarf-line-mapping.md)、[0026 Linux 本机目标](accepted/0026-linux-x86-64-native-host.md) |
| Runtime / ABI | [0008 value/allocation](accepted/0008-internal-value-and-allocation-abi.md)、[0009 closure](accepted/0009-concrete-closure-internal-abi.md)、[0015 Rc](accepted/0015-shared-owner-runtime-abi.md)、[0016 Borrow](accepted/0016-interprocedural-borrow-abi.md)、[0017 nullable](accepted/0017-nullable-handle-ssa-abi.md)、[0018 String](accepted/0018-string-owner-runtime-abi.md)、[0027 String clone](accepted/0027-explicit-string-clone-abi.md)、[0019 argv](accepted/0019-parameterized-process-entry-bridge.md)、[0023 iteration provider](accepted/0023-borrowed-sequential-iteration-provider.md)、[0024 growing recipe](accepted/0024-reject-parameter-growing-runtime-recipes.md) |
| 标准库 | [0012 bootstrap](accepted/0012-standard-library-bootstrap.md) |

[0044 project 语言版本字段](accepted/0044-project-language-version.md)按 2026-12-07 用户明确裁定接受，局部扩展 0022；实施/验收由 0898 维护。

[0051 锁定源码与项目工具](accepted/0051-locked-source-projects.md)扩展 0046 的来源选择，保留编译器只读约定。

[0046 本地源码模块与工作区](accepted/0046-local-source-modules.md)扩展 0022 的本地 manifest 与构建图。

[0045 受限线程的单态化入口契约](accepted/0045-thread-entry-contract.md)按 2026-12-09 用户明确确认接受，局部扩展 0034：T1 按具体闭包单态化入口，C ABI/POSIX 只是平台层策略，不做运行时类型擦除。

[0028 前端泛型body类型归一化](accepted/0028-frontend-generic-body-type-normalization.md)已按站立授权及独立准备审阅接受；实施/验收由0276维护。

[0029 普通借用结果延续](accepted/0029-ordinary-borrow-result-continuation.md)按 2026-10-07 用户明确批准接受，局部扩展 0016；实施/验收由 0288 维护。

[0030 范围 carrier 来源事实](accepted/0030-range-carrier-source-facts.md)只覆盖已批准 N1a 首片，
运输独立新描述符 mode 与根来源/end facts；实现与端到端验收由 0289 维护。

[0032 所有权细化层](accepted/0032-ownership-refinement-layer.md)与[0033 inline nullable 表示](accepted/0033-inline-nullable-representation.md)
按 2026-10-23 用户明确确认接受（0033 局部扩展 0018）；实施与验收由 0350 维护。

[0034 细化层闭包与 callable view](accepted/0034-refine-closures-and-callable-views.md)按 2026-10-28 用户明确确认接受（局部扩展 0009）：
lambda 体为细化层 thunk，Borrow 函数参数使用不拥有的 callable view，逃逸分析分 frontend / 细化层 / SSA verifier 三层；
scope 逃逸修复由 0363 维护，闭包家族实施由 0364 维护。

[0031 单文件 Unit driver 适配](accepted/0031-single-file-compilation-unit-adapter.md)按 2026-10-19 用户
对 Guide v0.45 的明确批准接受，局部扩展 0005；project 原显式 root 与发现政策保持。

[0035 最终调试产物发布](accepted/0035-final-debug-artifact-publication.md)按 2026-10-29 用户选择接受；由 SPEC-0366 实施。

[0036 独占闭包捕获使用持久根槽](accepted/0036-exclusive-closure-capture-storage.md)按 2026-12-30 用户明确同意接受，
局部扩展 0009 与 0034；由 SPEC-1570 实施。

[0037 一次根替换后 Break 的独立 owner 出口](accepted/0037-replace-break-owner-boundaries.md)
按 2026-11-10 用户明确确认接受；只涵盖有界双 catalog 见证，不开放一般 phi 或后缀消费。
[0038 路径化 owner 运输](accepted/0038-path-qualified-owner-transport.md)与
[0040 完整 loan 生命周期](accepted/0040-complete-loan-lifecycle-evidence.md)按 2026-11-10
用户对推荐方向的批准接受；0038 首片选 B，0040 先普通调用生命周期，实施由 SPEC-0341
限定。accepted 不表示共同消费、完整覆盖或下游已经实现。

[0041 借入的 nullable String 的非空视图](accepted/0041-borrowed-nullable-string-payload.md)
于 2026-11-17 经用户确认接受，由 SPEC-0392 实施。

[0042 新增 lang-cli-kernel 零 LLVM 纯内核成员](accepted/0042-lang-cli-kernel-workspace-member.md)
于 2026-12-02 经用户确认接受，局部扩展 0002，由 SPEC-0583–0588 实施。

[0043 新增 lang-codegen-kernel 零 LLVM 纯内核成员](accepted/0043-lang-codegen-kernel-workspace-member.md)
于 2026-12-05 经用户确认接受，局部扩展 0002 与 0042，由 SPEC-0634–0636 起实施。

[0047 项目测试源根](accepted/0047-project-test-roots.md) 定义单项目 manifest 的测试根与生产源码隔离。

[0048 新增 lang-frontend-kernel 所有权内核成员并以影子模式接入](accepted/0048-lang-frontend-kernel-ownership-shadow.md)
于 2026-12-13 经用户明确授权接受，局部扩展 0002、0042 与 0043，调整 J30 启动时机，由 SPEC-0960 实施。

[0049 单个 Int 快照闭包的内部同步一跳移交](accepted/0049-scoped-owned-int-snapshot-relay.md)
于 2026-12-19 经用户明确接受，局部扩展 ADR-0034 §4.1；[SPEC-1043](../specs/active/1043-scoped-owned-int-snapshot-relay.md) 已单独批准，正式验收待完成。

[0053 只在部分路径移走的资源用隐藏的可空槽析构](accepted/0053-conditional-owner-drop-slots.md)与
[0054 `own` 函数形参按具体闭包类型实例化](accepted/0054-own-callable-parameters.md)
按 2026-12-30 用户明确同意接受，分别局部扩展 0038 §2 与 0034 §4；accepted 不表示已实现。

## Proposed

[0025 递归 closure 环境句柄](proposed/0025-recursive-closure-environment-handles.md)仍为
native ABI 提议；SPEC-0211 的 Phase 3 事实运输不以其被接受为前提。

[0039 动态 capture 实例](proposed/0039-dynamic-capture-instance-provenance.md)仍为后续草案，
先解决 owner/loan 依赖和阶段映射；0025 未随本次方向批准而接受。
已有决定与在途复用见[决策盘点](d10-e2-decision-map.md)。0037 编号保留给已有本地
accepted 候选，未纳入本基线，不在此复制或重新接受。

[0050 分阶段将 lang-frontend-kernel 升级为 Phase 3 所有权诊断权威](proposed/0050-lang-frontend-kernel-production-takeover.md)
按 ADR-0048“后续升级”条款起草，定义阶段 A（诊断码/完整区间/次要标签与 Kani 审计）→
阶段 B（范围内诊断切片接管与 LSP 同步）→ 阶段 C（`cleanup` 接管与旧路径退役）的准入门禁与回退合同。

[0052 Koven 静态库、动态库导出与双向 C ABI（v0.1）](proposed/0052-c-abi-library-export.md)
定义与 V1 Refine/SSA 主路径及 V2 内核接管解耦的 C ABI v0.1 最小合同、显式白名单导出、
独立库调试 CU 根、原子产物提交与 `kovenc build --lib-kind` CLI 入口。

[0055 Koven 调用 C ABI 导入路线（I0 / FF0 合同与 I1 私有原型）](proposed/0055-c-abi-import-ff0-i1.md)
记录 Koven 主动调用外部 C 函数的 J22 五条边界合同、`CCallSitePlan` / `ReverseImport` 复用与缺口对账，
以及不触碰 V1 公开语法和 `X10` 排期的 I1 私有标量/Unit 后端原型边界。


新决策使用 [TEMPLATE.md](TEMPLATE.md) 并先放入 `proposed/`。改变 accepted 决定时新增 ADR；完整被取代的旧记录
进入 archive 并建立双向取代关系；局部扩展保留旧 ADR 的其他决定，只追加双向关系。

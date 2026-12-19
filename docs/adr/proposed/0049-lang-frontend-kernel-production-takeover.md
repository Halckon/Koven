# ADR-0049：分阶段将 `lang-frontend-kernel` 升级为 Phase 3 所有权诊断权威

> **性质**：架构决策记录 · **状态**：proposed · **读取时机**：评估或实施所有权内核从影子模式升级为生产判定者、扩展诊断码/Span 对照或退役旧所有权数据流时 · **唯一真源**：本 ADR 的分阶段接管边界、准入门禁与回退合同

## 状态

proposed

## 接受依据

不适用（`proposed`）。本 ADR 依据 [ADR-0048](../accepted/0048-lang-frontend-kernel-ownership-shadow.md)“后续升级”条款及 [J30](../../proposals/evolution-08-compiler-ir-escape-simd-selfhost.md#24-决断) 门禁起草，须经用户明确确认后方可转为 `accepted` 并启动阶段 B/C 生产接管实现。

## 背景

[ADR-0048](../accepted/0048-lang-frontend-kernel-ownership-shadow.md) 以纯影子模式将 `lang-frontend-kernel` 接入 `lang-frontend` 与 `lang-cli`，不改变任何诊断、lowering facts 或退出码。经过多轮投影补齐，影子线已达到以下实测基线：

- **全仓语料**：817 个用户 `.ko` 文件 / 2342 个顶层函数中，`agree=2332`、`divergences_or_errors=0`，仅余 10 个明确边界 `out_of_scope`（6 例 `L0162` 无证明来源的借用返回、1 例 `L0164`、1 例 `inout_result_source_boundary.ko::view`、2 例 `val` 局部容器元素赋值/借用）；
- **随机差分**：1000 种子 fuzz 压测下 `divergences=0`、`accept_oos=0`；
- **升级后的诊断码、完整主区间与次级标签对照**：影子对照已升级为“完整主区间 `start..end` 重合 + `L0131`–`L0138` 严格 1-to-1 诊断码映射（新增 `code-differs`）+ `Failure::Reject.conflict` 与前端 `DiagnosticLabel` 次级区间重合（新增 `conflict-differs`）”，并拆分了 `ILLEGAL_OWNED_CAPTURE`（`L0138`）与 `IMMUTABLE_CAPTURE`（`L0135`）、对齐了借用局部/`for` 迭代源/保留 receiver/闭包捕获与字段实参的冲突来源区间；全仓 817 个文件保持 `agree=2332`、`divergences_or_errors=0`，200 种子随机差分压测达到 `agree=2404`、`failures=0`；
- **前置实证与形式化底座**：[IR0 归因实证](../../proposals/ir0-ownership-graph-draft.md#13-首轮真实主干采样实证92383a60e428bc5d2026-11-28)（56 条真实 `fix` 提交中图可消除占比 64.3%–66.1%，跨过 50% 止损门槛）与 `formal/v2_kernel/`（25 个 Lean 4 包 / 216 条无界模型定理）均已就位。

与此同时，当前距离直接取代前端 `analyze_basic_unit_ownership` / `analyze_final_basic_unit_ownership` 仍有明确缺口：

1. **多错误策略与非冲突次级标签尚未对齐**：`Failure::Reject` 已对齐单次拒绝的 `conflict: Option<Span>` 次级标签，但尚未与前端的多错误收集（`linear_diagnostics` 扩展至一般 CFG 或明确首错策略）及先前移动点等其余标签对照；
2. **实现级安全审计与有界检验待补齐**：生产边界 4 项审计与 `#[cfg(kani)]` harness 尚未完成；
3. **析构规划与 LSP 尚未接入**：`lang-frontend-kernel::cleanup` 与 `return_origin` 尚未进入生产影子，LSP 亦未接入内核路径。

若长期停留在纯影子模式，两套所有权实现并存的维护成本无法回收；若一步全量替换前端检查器与 lowering facts，则风险过高且直接冲击 [ADR-0032](../accepted/0032-ownership-refinement-layer.md)。因此需要明确分阶段接管合同。

## 决策

### 1. 三阶段渐进接管路线

所有权内核按 A → B → C 三个可独立验收、可回退的阶段升级为生产权威：

#### 阶段 A：影子升级与接管前缺口收口（零可见行为变化，当前可执行）

- **诊断码与完整主区间门禁（已落地）**：`ShadowOutcome` 核对完整主区间 `start..end` 并新增 `CodeDiffers` 分歧类别，同时收口显式 `&` 实参标记、顺序容器元素赋值区间宽度与 `borrow val` 元素下标 `L0135`/`L0136` 优先级；`scripts/check_ownership_shadow.py` 全仓与 200 种子随机差分均保持 0 分歧。
- **消除诊断码临时别名（已落地）**：在 `lang-frontend-kernel` 拆分 `ILLEGAL_OWNED_CAPTURE`（`Op::MoveCapture`，对应 `L0138`）与 `IMMUTABLE_CAPTURE`（`Root::Captured` 且外层 place 可写，对应 `L0135`），使内核拒绝码到前端 `L0131`–`L0138` 严格 1-to-1。
- **次要标签（`conflict`）对照（已落地）**：`ShadowOutcome` 新增 `ConflictDiffers`，核对 `Failure::Reject.conflict` 与同主区间、同诊断码前端诊断的 `DiagnosticLabel` 区间一致，并对齐 `borrow val`、`for` 迭代源、保留 receiver、闭包捕获及字段实参的冲突来源区间；全仓 817 文件与 200 种子随机差分均保持 0 分歧。
- **实现级安全审计（待执行）**：按 [v2 内核形式化验证计划](../../proposals/v2-kernel-formal-verification-plan.md) 完成 4 项生产边界映射审计（错误优先级与短路顺序、CFG 支配顺序、owner/loan 互斥分类、checked 算术与索引边界），并为 `lang-frontend-kernel` 补齐 `#[cfg(kani)]` 有界检验 harness。

#### 阶段 B：范围内诊断切片接管（首次可观察切换，须本 ADR 转为 `accepted`）

- **接管边界**：仅对 `project_function` 返回 `Ok(Projection)`（非 `OutOfScope`）且不落入 `FRONTEND_UNSUPPORTED`（`L0164`/`L0167`/`L0170`）的用户函数，由 `lang-frontend-kernel` 产出 Phase 3 语义诊断；其余函数自动回退至旧前端检查器。
- **诊断渲染与多错误策略**：
  - 诊断文案与渲染留在 `lang-frontend`，遵守 [ADR-0003](../accepted/0003-diagnostic-architecture.md) 与 [ADR-0004](../accepted/0004-source-span-position-model.md)，不向 `lang-frontend-kernel` 引入 I/O 或文本格式化；
  - 接管前须二选一并明文固定多错误行为：要么将内核的多错误收集（`linear_diagnostics`）扩展至一般 CFG 以保持同函数多诊断，要么在独立 Spec 中明确批准接管切片的“按函数首错”策略。
- **保持 ADR-0032 细化层隔离**：阶段 B 仅切换 Phase 3 诊断权威，不改动 lowering/ownership facts 协议；细化层与 SSA 构造继续消费现有事实，确保诊断接管与下游代码生成解耦。
- **CLI 与 LSP 一致性**：`kovenc check`/`build`/`run`/`test` 与 LSP（[ADR-0021](../accepted/0021-lsp-explicit-source-set-protocol.md)）共用同一 Phase 3 判定入口，避免编辑器与命令行出现分裂诊断。
- **显式回退开关**：提供环境变量紧急回退至旧前端诊断路径；任一受接管函数触发 `KernelFailed`（`Invalid`/`Unsupported`）时按内部错误上报并允许即刻回退。

#### 阶段 C：析构规划接管与旧路径退役（对应演进路线 `IR2 → IR3`）

- 将 `lang-frontend-kernel::cleanup`（`dag_flags` / `flow_flags`、纯移动立即释放与词法析构顺序）接入生产影子，与现有析构计划和条件 `DropFlag` 全仓对照至 0 分歧；
- 接管析构规划并退役旧 AST 所有权数据流与双轨析构第二轨道（`IR3`），另行评估是否取代或修订 [ADR-0032](../accepted/0032-ownership-refinement-layer.md)；
- 完成 `IR3` 后，在生产管线启用 `L1` 流敏感借用结束点。

### 2. 现有 10 例全仓边界的处置

- **借用返回/延续边界（8 例）**：6 例 `L0162`、1 例 `L0164`（`g10-borrow-return.ko::scan`）与 1 例 `inout_result_source_boundary.ko::view` 在阶段 B 保持回退旧路径，待 `return_origin` 接入与 `L1` 演进后逐步收口。
- **`val` 局部容器元素赋值/借用（2 例）**：`sequential-containers.ko::containers` 与 `basic.ko::containerPass` 涉及前端现状与 Guide 10 可变 place 定义的分歧，须在进入阶段 B 前单独裁决（对齐 Guide 10 拒绝或修订 Guide 10 放行）。

## 替代方案

### 方案 A：一步全量替换前端检查器与 lowering facts

拒绝。同时改动 Phase 3 诊断、析构计划与细化层事实协议会引入不可控的回归面，且违背 ADR-0032 将前端分析与细化层解耦的边界。

### 方案 B：长期停留在纯影子模式

拒绝。两套所有权判定逻辑长期并行维护，无法回收 IR0 实证中占比 64.3% 的跨层与重复分派返工，也无法为 `L1` 流敏感借用和 `C1` `DropPolicy` 提供单一权威内核。

### 方案 C：阶段 B 仅接管 CLI、暂不接入 LSP

拒绝。同一份源码在 IDE 与 `kovenc check` 中给出不同所有权诊断或不同主区间，会直接损害开发者信任并增加排障成本。

## 后果

收益：

- 阶段 A 零风险地把影子门禁从“粗粒度起点一致”提升到“诊断码 + 完整主区间 + 次要标签一致”，提前暴露接管前全部隐性差异；
- 阶段 B 把诊断权威切换与 lowering facts 迁移解耦，支持按函数切片回退；
- 阶段 C 顺畅衔接 `IR2`/`IR3` 与 `L1` 演进路线，避免推倒重来。

代价与风险：

- 阶段 B 期间需要短期维护内核与旧检查器两套诊断路径的回退分派；
- 若在阶段 B 采用多错误收集，需要扩展 `lang-frontend-kernel` 的一般 CFG 多诊断能力；若采用首错策略，需接受部分单函数多错测试快照更新；
- 阶段 A 拆分拒绝码会小幅调整 `lang-frontend-kernel` 的公开拒绝码枚举/常量与离线测试断言。

## 关联

- 相关 Spec：待本 ADR 接受后立项
- 局部扩展的 ADR：[ADR-0048](../accepted/0048-lang-frontend-kernel-ownership-shadow.md)
- 相关既有 ADR：[ADR-0003](../accepted/0003-diagnostic-architecture.md)、[ADR-0004](../accepted/0004-source-span-position-model.md)、[ADR-0021](../accepted/0021-lsp-explicit-source-set-protocol.md)、[ADR-0032](../accepted/0032-ownership-refinement-layer.md)
- 相关提案：[IR0 草案](../../proposals/ir0-ownership-graph-draft.md)、[演进总纲之十三](../../proposals/evolution-13-implementation-roadmap.md)、[v2 内核形式化验证计划](../../proposals/v2-kernel-formal-verification-plan.md)
- 取代的 ADR：无
- 被以下 ADR 取代：无

# ADR-0048：新增 `lang-frontend-kernel` 所有权内核成员并以影子模式接入

> **性质**：架构决策记录 · **状态**：accepted · **读取时机**：变更 workspace member、所有权内核边界或内核在生产管线中的角色时 · **唯一真源**：本 ADR 的边界与依赖合同

## 状态

accepted

## 接受依据

2026-12-13 用户明确授权启动所有权内核的生产接入：
- 新增 crate，接入 `lang-frontend` 与 `lang-cli`；
- 首个切片取影子模式；
- crate 命名为 `lang-frontend-kernel`；
- 离线内核源码迁入新 crate，不保留副本。

同日用户判断：细化层剩余工作（SPEC-0392 收尾、E2/E3 扩展清单）不阻塞内核接入。本 ADR 据此局部扩展 [ADR-0002](0002-bootstrap-workspace-layout.md)、[ADR-0042](0042-lang-cli-kernel-workspace-member.md) 与 [ADR-0043](0043-lang-codegen-kernel-workspace-member.md)，并调整 [J30](../../proposals/evolution-08-compiler-ir-escape-simd-selfhost.md#24-决断) 的启动时机。

## 背景

前端的 `analyze_basic_unit_ownership` 与 `analyze_final_basic_unit_ownership` 是所有权诊断的唯一判定者。

[离线所有权内核](../../proposals/offline-kernel-development-plan.md)位于 `scripts/loan_kernel/rust`，是只用标准库的确定性分析：
- 宿主把函数体投影为中立输入 `Input`（局部槽、CFG、`Op`、源码区间），`check_flow` 给出接受或首个拒绝；
- 测试宿主 `scripts/loan_kernel/phase2_replay` 从 `lang-frontend` 的语法树、名称和类型事实构造投影，再与前端判定对照；
- 宿主无法证明的形态报告范围外，不作判定；
- 在仓库全部 `.ko` 语料上，可对照的 1620 个函数与前端的接受或拒绝、主区间起点全部一致。

目前内核在两个游离的私有 Cargo 工作区里，生产管线不调用它，真实项目上也没有对照证据。

J30 原定在细化层迁移完成后、并先有新 ADR 时才启动，目的是不在进行中的迁移上叠加另一次迁移。影子接入不改变细化层消费的任何事实：[ADR-0032](0032-ownership-refinement-layer.md) 的细化层仍只读前端 ownership facts，内核不产出 lowering 事实。两条线修改的产物不重叠。

## 决策

### 新成员与依赖边

- 新增第八个 workspace member `crates/lang-frontend-kernel/`（library crate）。
- 内容由 `scripts/loan_kernel/rust` 迁入：中立输入、结构校验、所有权、清理与返回来源检查，以及不依赖外部语料的测试。算法源码只保留这一份。
- 依赖差分语料或 Python 参考演算的测试、测量与轨迹 example 留在 `scripts/loan_kernel/rust`，改为离线差分包 `koven-offline-kernel-replay`，经路径依赖新 crate。
- 约束：零第三方依赖、零内部 workspace 依赖、无 I/O、crate 级 `#![forbid(unsafe_code)]`。
- 新增唯一一条直接依赖边 `lang-frontend → lang-frontend-kernel`，合计七条，保持单向无环。
- 同步更新 `scripts/check_workspace_dependencies.py`、`scripts/check_docs.py` 与 workspace 文档。

### 投影适配层

- 从 AST、名称与 typed facts 到中立输入的投影放在 `lang-frontend` 的所有权模块内，取代 `phase2_replay` 中的测试副本，只保留一份实现。
- 投影只读阶段产物，不修改 typed/ownership facts，不参与 trial rollback。
- 无法证明的形态返回结构化的范围外原因，不 panic。

### 影子模式

- 首个接入只做对照：内核结果不改变任何诊断、typed/ownership facts、SSA 或产物。
- `lang-frontend` 提供按函数的对照报告，分为一致、分歧（含方向）与范围外三类。库 crate 不打印。
- `lang-cli` 用隐藏开关渲染报告，默认关闭，不影响退出码。
- LSP 本轮不接入。

### 后续升级

内核成为判定者（附加诊断、范围内接管或取代前端检查器）属于可观察行为变化，须另立 ADR 或 Spec 并由用户决定。

### 离线差分

- `phase2_replay` 继续作为独立差分宿主与语料对照工具，改为经路径依赖使用新 crate 与生产投影。
- Python 参考演算保持不变。

## 替代方案

### 方案 A：内核作为 `lang-frontend` 的内部模块

拒绝。纯判定与前端事实耦合后无法独立审阅、测试或做有界验证。这与 ADR-0042、ADR-0043 拆出纯内核的理由相同。

### 方案 B：保留离线副本，生产另行维护

拒绝。两份判定算法会漂移，差分证据无法证明生产行为。

### 方案 C：首个切片即附加诊断或范围内接管

暂不采用。内核在语料上无分歧，但真实项目上还没有对照证据。按用户选择，先以影子模式积累证据。

## 后果

收益：
- 内核在生产管线中持续接受真实项目的对照，分歧可以复现；
- 投影与判定各只有一份实现，离线差分直接覆盖生产代码。

代价与风险：
- workspace 成员增至八个，依赖边增至七条，门禁与文档需要同步维护；
- 投影迁入 `lang-frontend` 后要遵守生产代码的尺寸、诊断与确定性规则；
- 影子模式开启时多一次按函数的分析，默认关闭，不计入常规构建成本。

## 关联

- 相关 Spec：[SPEC-0960](../../archive/specs/0960-ownership-kernel-shadow.md)
- 局部扩展的 ADR：[ADR-0002](0002-bootstrap-workspace-layout.md)、[ADR-0042](0042-lang-cli-kernel-workspace-member.md)、[ADR-0043](0043-lang-codegen-kernel-workspace-member.md)
- 取代的 ADR：无
- 被以下 ADR 取代：无

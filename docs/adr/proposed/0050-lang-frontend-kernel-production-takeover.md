# ADR-0050：分阶段将 `lang-frontend-kernel` 升级为 Phase 3 所有权诊断权威

> **性质**：架构决策记录 · **状态**：proposed · **读取时机**：评估或实施所有权内核从影子模式升级为生产判定者、扩展诊断码/Span 对照或退役旧所有权数据流时 · **唯一真源**：本 ADR 的分阶段接管边界、准入门禁与回退合同

## 状态

proposed

## 接受依据

不适用（`proposed`）。本 ADR 依据 [ADR-0048](../accepted/0048-lang-frontend-kernel-ownership-shadow.md)“后续升级”条款及 [J30](../../proposals/evolution-08-compiler-ir-escape-simd-selfhost.md#24-决断) 门禁起草，须经用户明确确认后方可转为 `accepted` 并启动阶段 B/C 生产接管实现。

## 背景

[ADR-0048](../accepted/0048-lang-frontend-kernel-ownership-shadow.md) 只允许只读对照。
前端仍负责正式诊断和降低事实。SPEC-1083 以 `main@c073a0695` 的 817 个用户文件重建基线。
在 2,342 个顶层函数中，原先 2,332 个一致，10 个范围外。新对照增加了可追溯的来源错误和
[更严格的判定](../../architecture/ownership-kernel-shadow.md)。同一条拒绝能对齐，仍无法证明多错顺序、所有标签或资源生命周期一致。

[IR0 两轮归因](../../proposals/ir0-ownership-graph-draft.md)中近期完整窗口只有 4/25 笔修复可能受益。
排除只涉及影子的修复后为 4/8，样本太少。尚需证明增加转换和验证后的净收益。
[形式化验证](../../proposals/offline-kernel-formal-verification.md)已覆盖部分抽象模型和有界输入，
还需证明实际前端投影、Rust 内核与每个调用点满足这些前提。

## 决策

### 阶段 A 影子对照与接管前验证

- 当前仅执行 ADR-0048 范围内的工作。完整主区间、已知诊断码和内核提供的冲突来源须同时匹配同一条前端语义拒绝。映射可以多对一，例如两种不可用均映射到 L0131。未映射的拒绝必须暴露差异。
- 在拟接管范围内补齐多错误、历史移动点、冲突标签角色、作用域和精确来源。对照公开清理事实和独立轨迹，保留范围外、未运行以及内核输入无效的计数和原因。
- 按[验证计划](../../proposals/v2-kernel-formal-verification-plan.md)核对错误优先级、支配顺序、所有权与借用分类、算术与索引边界。已于 `feature/spec-1180-v2-next` 覆盖全部 8 个顶层业务模块，共 17 个 `#[cfg(kani)]` harness：`ownership::slots`（3）、`field_reborrow`（2）、`cleanup`（2）、`graph`（2）、`destructure`（2）、`receiver`（2）、`return_origin`（2）与 `field_values`（2），本机 `cargo kani -p lang-frontend-kernel` 全部通过（17/17 成功、0 失败，含编译总耗时 `24.04s`）。Lean 模型与有界 Kani/差分均不替代完整生产精化证明。
- 满足 [M1 和 M2](../../proposals/v2-kernel-roadmap.md) 及相应切片的验收后，再评审是否切换。当前没有任何获批的生产接管范围。

### 阶段 B 按能力切换诊断

- 本 ADR 获批后仍须独立 Spec 明确切片资格。K02 只考虑直线代码、局部变量和整值移出。借用、分支、循环、捕获及组合控制流按 K03–K08 分别验收。成功返回 `Projection` 本身不授予切换资格。
- 投影范围外、未运行对照、前端能力受限或缺失证明时继续使用原检查器。已准入函数出现 `Invalid`、`Unsupported` 或未解释差异，须记录内部故障并阻止该切片发布，整段回退至原检查器。禁止将内核故障当作语言拒绝或成功验证。上线前演练统一回退，禁止把两条路径的诊断拼接成一个结果。
- CLI 与 LSP 共用同一个 Phase 3 入口和回退配置。沿用 [ADR-0003](../accepted/0003-diagnostic-architecture.md)、[ADR-0004](../accepted/0004-source-span-position-model.md)，内核不负责文本渲染。默认保持前端多诊断行为，改变错误数量或顺序须另行批准。
- 此阶段维持 [ADR-0032](../accepted/0032-ownership-refinement-layer.md) 的降低与细化边界。诊断接管不得隐含改变下游事实或产生两套不一致的判定。

### 阶段 C 析构与消费者迁移

先按逐路径的初始化身份、覆盖、转移、借用结束、条件析构与顺序对照清理计划。
Refine 读取已检查图的试点、正式切换和旧检查器退役分别设决策点。只有经批准的 R01–R04
逐项通过独立 SSA 校验、翻译保真和必要回归，且无剩余消费者后，才可删除旧路径。
本提案不启用 L1 或其他候选语言规则。

### 基线边界的处理

- 原 6 个 L0162 中，5 个可按同函数的已跟踪形参身份核对。`z23_neg_borrow_escape.ko` 的局部来源按同类型构造与自有槽核对，借用别名等未获证明的来源仍须单列。
- `g10-borrow-return.ko::scan` 和 `inout_result_source_boundary.ko::view` 涉及前端不支持的借用延续 L0164。不得用实现缺口推断语言拒绝。`shadow.rs` 已将 `FrontendUnsupported` 置于 `OutOfScope` 之前，`check_ownership_shadow.py` 基线已收敛为 `out_of_scope=0`、`frontend_unsupported=2`（`KNOWN_EXCLUSIONS = ()`、`KNOWN_FRONTEND_UNSUPPORTED = 2`，全仓 `agree=2401 divergences_or_errors=0`）。
- `sequential-containers.ko::containers` 与 `basic.ko::containerPass` 的元素写入和独占借用已能[对照现有前端](../../../scripts/loan_kernel/phase2_replay/tests/general_element_access.rs)。[Guide 12](../../guide/12-collections-destructuring.md) 分别说明元素替换与变异成员对接收者的要求。进入生产切片前仍需核对 `val` 根的权限边界，影子一致不构成接管批准。
- [CB-01 的两个样例](../../../scripts/loan_kernel/phase2_replay/tests/selected_capture.rs)可以逐臂核对捕获和未选环境的清理。跨分支所选闭包的身份及捕获结束点仍无直接证据，两个选择函数继续列为范围外。

## 替代方案

- 一次性替换诊断和全部 lowering facts 会同时改变多个 Phase 的输入，无法隔离回退。
- 保留影子作为长期检查工具在近期仍可行。如果迁移收益不足，继续这一方案，控制重复实现的范围。
- 仅切换 CLI 会导致相同源码在编辑器和命令行的诊断不一致。

## 后果

阶段 A 能发现原本只比较起点时遗漏的差异。阶段 B 和 C 分开后可以先验证诊断，再改变消费者。
代价是迁移期要维护两条路径、核对多错误行为并反复验证回退。若没有足够收益或无法保持兼容，停止扩大接管范围。

## 关联

- 相关 Spec：SPEC-1083 仅验证影子。生产切片待本 ADR 接受后另行立项
- 局部扩展的 ADR：[ADR-0048](../accepted/0048-lang-frontend-kernel-ownership-shadow.md)
- 相关既有 ADR：[ADR-0003](../accepted/0003-diagnostic-architecture.md)、[ADR-0004](../accepted/0004-source-span-position-model.md)、[ADR-0021](../accepted/0021-lsp-explicit-source-set-protocol.md)、[ADR-0032](../accepted/0032-ownership-refinement-layer.md)
- 相关提案：[IR0 草案](../../proposals/ir0-ownership-graph-draft.md)、[演进总纲之十三](../../proposals/evolution-13-implementation-roadmap.md)、[v2 内核形式化验证计划](../../proposals/v2-kernel-formal-verification-plan.md)
- 取代的 ADR：无
- 被以下 ADR 取代：无

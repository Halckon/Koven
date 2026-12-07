# v2 内核形式化验证提案：设计期小演算机证与实现期原生双轨策略

> **性质**：非规范候选设计 · **状态**：未启用 · **读取时机**：规划或评审 v1.1–v2.2 新内核（所有权图、统一 Loan/Origin、通用能力引擎、Existential、U0 别名合同）的形式化验证路线时 · **唯一真源**：本页维护 v2 形式化验证分层策略与边界审计清单；现行语义仍以 [Guide v0.47](../guide/README.md) 为准，v1 F6 账本见 [F6 前置设计](parser-formal-verification/f6-machine-proof-design.md)

本文不修改或启用任何 Guide 规则，不批准 Spec/ADR，也不授权实现。它在 v1 F6 四条轨道（`lang-frontend` 64 片、`lang-cli-kernel` 45 片、`lang-lsp` 16 片、`lang-codegen-kernel` 45 片，合计 **170 片 / 1,026 条 Lean 4 定理 / 503 个 Kani harness**）基本收口的节点上，提出面向 [演进总纲之一](evolution-01-kernel-and-decisions.md) 与 [之十三](evolution-13-implementation-roadmap.md) 的 v2 内核形式化验证方案。

## 1. v1 F6 工程复盘与重心迁移

v1 阶段采用“事后抽离纯判定核 + Lean 4（零 Mathlib）+ Kani 有界检验”的双轨路线，验证了零第三方依赖纯内核在双宿主 CI 下的可维护性，同时也暴露了三点关键经验：

1. **高价值收益来自生产边界与数值极值，而非单纯堆叠定理数量**：
   - 在轨道 D 生产接线审计中，通过逐项核验 `owner`/`loan` 事实到纯核枚举的映射，发现了 `nullable_loan_presence_contract` 中 `nullable_string_payload` 与 `InlineNullable`/`MapResult` 重叠导致的分支抢占边界缺陷（已修复并补齐双轨测试）。
   - 在轨道 D `integer_fits_bound` 的 Kani 检验中，直接捕获了 `verify_operation::integer_fits` 对 `u127` 执行 `1_i128 << 127` 触发有符号最高位溢出的真实生产缺陷（已通过 `bits >= 127` 边界修复并经 Kani 复验）。
2. **v1 过渡性特判不应继续无限细分**：[之十三 §4.2–4.4](evolution-13-implementation-roadmap.md#42-阶段一归一与测量v11) 明确，v1 的多条按语法家族拆分的专用路径（迭代 provider、范围 carrier、callable view、scoped Map/closure 特判、双轨析构第二轨道）将在 v1.1–v2.1 逐步退役。继续向这些过渡代码深挖细碎切片的边际收益递减。
3. **v2 的杠杆点在“小内核前置机证 + 原生分层”**：v2 基底能力内核（KB1–KB7）比 v1 更小、更统一，适合在设计期先对核心小演算做结构性健全性证明，在实现期从第一天起按“纯核 + 双轨 CI + 边界映射审计”落地，避免 v1 先写耦合代码再回抽的返工。

## 2. 设计期（v1.1 / v2.0 入口前）：KB1–KB5 统一小演算机证

衔接仓库已有的四份离线有界原型（[借用内核演算](loan-kernel-calculus.md)、[析构义务模型](drop-obligation-model.md)、[失败清理模型](failure-cleanup-model.md)、[能力推导模型](capability-derivation-model.md)）与 [覆盖与欠账](kernel-prototype-coverage.md)，建议在 `formal/v2_kernel/` 下建立零 Mathlib 的 Lean 4 核心演算模型，优先证明跨越 v2–v4 长期复用的核心不变量，而非单点分支枚举：

| 基底能力 | 对应演进步骤 | 设计期核心证明义务（Lean 4 模型级，优先无限/结构归纳） |
|---|---|---|
| **KB1 析构义务** | C1、IR2 | 单轨 `DropPolicy` 叠加 place 级裸指针屏障（[之一 D10](evolution-01-kernel-and-decisions.md#4-决断)）后，任意控制流（含失败出口与条件移动）上每个需析构 owner 恰好清理一次；“消费并解除析构”不触发双重释放或泄漏 |
| **KB2 / KB3 统一 Loan 与 Origin** | L0–L4、IR1/IR3 | 所有权图上 `origin = loan 集合` 的单调不动点收敛；流敏感借用结束（L1）、`borrow T` / `(borrow T)?`（L2）、含借用字段的只读/独占视图（L3/L4）均满足“持有者存活期内来源不失效、无冲突重叠访问、不可逃逸值不出界” |
| **KB4 通用能力推导** | C0、C3 | `Copyable` / `Transferable` / `Escapable` / `Shareable` / `DropPolicy` 共用单一结构推导引擎的终止性、单调性与“仅由结构与叶子公理决定、不可伪造”性质 |
| **KB5 存在类型抽象** | X0–X3 | `pack` 永不隐式分配、`open` 作用域不逃逸、被擦除载荷的能力位与析构表在跨边界调用中精确保持 |

> **入口与阻塞策略**：沿用 [之十三 §4.2](evolution-13-implementation-roadmap.md#42-阶段一归一与测量v11) 原则——有界原型与核心小演算核心引理用于拦截设计缺陷，不要求在阶段一纯重构（IR0–IR3 影子等价版）前一次性完成全语言机械化健全性证明；但进入 L2/L3/L4/X2/X3 语义启用前，对应小演算的核心不变量须完成机证。

## 3. 实现期（v1.1–v2.2）：原生双轨架构与生产边界映射审计

当阶段一（IR1/L0 所有权图、C0 能力引擎）与阶段二/三（L2–L4、X0–X3、C1–C2）进入生产实现时，采用“原生双轨 + 边界审计 + 影子差分”三层防线：

### 3.1 原生纯核分层（沿用 ADR-0043 模式）
- 新内核的纯判定、状态转移、冲突矩阵、能力格与 ABI 边界策略，从首份 Spec 起即写入零第三方依赖、零 I/O、零 LLVM 依赖的纯 kernel 模块（`#![forbid(unsafe_code)]`），生产编译器仅作为薄适配层调用。
- 同步产出对应 Lean 4 模型定理与 Kani `#[cfg(kani)]` harness，接入路径触发的轻量双轨 CI，杜绝“先写耦合实现、事后再补证明”的漂移窗口。

### 3.2 四项强制生产边界映射审计清单
v2 实现期评审不再以“新增定理条数”为主要指标，每个新切片合入前必须核验以下四项生产调用边界映射：

1. **错误优先级与短路顺序**：当输入同时违反多条规则（如 `ValueUnavailable` vs `OwnerLoanConflict`、`LoanInactive` vs `SuspendedRootUse`）时，纯核返回的状态优先级及调用点是否提前 `return` / 继续累加诊断，必须与规范和参考实现逐条一致。
2. **支配关系与 CFG 顺序事实**：block-parameter 与 instruction-result 的入口可用性、同块定义不可作为入口可用、入口块无前驱、不可达环与回边汇合的单调性，必须核对调用方传入的 CFG 事实未被误反转或遗漏。
3. **Owner / Loan 事实分类互斥性**：将生产类型/实体映射到纯核枚举时，必须检查各分支谓词是否存在交集（如 `nullable_string_payload` 与 `InlineNullable`/`MapResult`），对存在交集的子集必须建立显式先后序并写明对应单测与 Kani 断言。
4. **算术、位宽与索引边界无溢出**：所有位宽移位、字节长度上界、预算乘法与数组/槽位索引计算必须显式使用 checked/saturating 语义，并由 Kani 在全输入位宽上验证零溢出、零越界。

### 3.3 影子模式参考差分（降低 TCB 缝隙）
- 在阶段一 IR1/L0 影子验证阶段，将设计期参考检查器与生产所有权图检查器在一致性矩阵上做双轨差分，直接验证“生产适配层 + 纯核”与参考演算在可观察诊断集合上的一致性，弥补 Lean 4 模型与生产 Rust 源码之间的精化间隙。

## 4. v2.1 专项：U0 别名合同与失败安全机检

在阶段三/四开放用户级 `unsafe` 之前，结合 [U0 + FF0 候选合同](unsafe-aliasing-contract-outline.md) 与 [U0 硬门槛证据账本](u0-ub-harness-evidence.md)：
- 将 AL1–AL8（别名与来历规则）及 FS1–FS8（失败安全：被调函数可能不正常返回时的析构与屏障约束）整理为精简操作语义模型，在 Lean 4 中核验核心非别名与屏障保持性质。
- 将 UB1–UB11 最小反例集做成机器可复现的反例见证，并与 ASan/UBSan/TSan 实测账本对照，作为 U3 向用户开放 `unsafe` 的前置证据之一。

## 5. 证据边界与非目标

- **严格区分证据等级**：Lean 4 轨产出 `proved (model, unbounded)` 或 `proved (model, complete finite domain)`；Kani 轨产出 `validated (bounded Rust)`；参考差分产出 `tested (differential)`。在无端到端编译器精化证明前，均不得宣称全输入生产 G4 证明。
- **不引入重型工具链耦合**：Lean 4 工程保持零 Mathlib 与版本锁定；Kani 仅作用于 `#[cfg(kani)]` 独立测试目标，不污染常规构建与工作区依赖拓扑。
- **非规范声明**：本提案仅用于路线评审；任何阶段启动均需在对应阶段入口条件满足后另立正式 ADR 与实施 Spec。

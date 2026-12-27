# SPEC-1441：LP-01 两个不变外层 owner 与 fresh carrier 的裸 Break

> **性质**：实施合同 · **状态**：approved · **读取时机**：实施和验收本有界 E2/E3 切片时 · **唯一真源**：本实施范围与验收，语言语义以现行 Guide 为准

| 字段 | 值 |
|---|---|
| 状态 | approved |
| Goal ID | `KOV-P4-1441` |
| 所属 Phase | Phase 3、4（消费既有 Phase 2 typed facts） |
| 语言规范 | 批准时 [Guide v0.101](../../guide/README.md)，[Guide 10](../../guide/10-ownership-borrowing-drop.md)；无新规范启用 |
| 批准依据 | 2026-12-27 17:20 SGT 用户批准三项窄实施合同；仅本文件范围，未授权更广形态或 Guide/ABI 变更 |
| 前置 Spec | [SPEC-0341](0341-shared-lowering-core.md)（既有统一管线） |
| 前置 ADR | 无 |
| 关联 ADR | [ADR-0032](../../adr/accepted/0032-ownership-refinement-layer.md) |
| 阻塞项 | 实际窄凭据、机械 Refine、原样正负验收及最终交付，均需独立真实证据 |
| 影响范围 | lang-frontend、lang-codegen、lang-cli 定向验收 |
| 语言语义变更 | 否，不改变 Guide/公开语法/ABI；本批准不等于实现、默认启用或已合入 |

## Goal

闭合已定义资源语义中的一个剩余普通 while 组合：两不变外层 owner 保持原生成代，fresh carrier 的实际裸 Break 和自然边清理均准确，循环后的原有读取和逆序退役不变。

## 1. 已发生证据与范围

冻结基线为 [lp01_two_invariant_outer_fresh_carrier.ko](../../../conformance/refine-extended/pending/lp01_two_invariant_outer_fresh_carrier.ko)：两个先声明的不可变独占 Guard（older、younger）、每轮一个 fresh item、take 真臂实际 sink 消费/假臂保留、状态更新后普通 guard。仅将原 guard 的裸 continue 改裸 break，保留循环外两个正式读取和正常词法退出；零轮以原 header 变体、移交或保留轮以原 guard 变体对照。原有单 outer Break、两 outer Continue 和有界两 outer Return 是可复用基础，不能替代本形态证据。

独立 future-only 候选 6ac4a827 在 8ed7c9db 原样正例 0/1：零轮、移动及保留 Break × Single/Project 六组合的 check/build 全部 deferred ownership codegen facts，无产物、无 native；两个移动 outer 负控 1/1，双入口首个真实 L0131 且无产物。日志 SHA-256 9762388c6622cc6fae61877bb0bbe9c1175878d3530e3d38f17ec295e816d837、807d8de3bdd4a50f24842830f662e6726d7dd42135f4814adb70a5cf9c6922f0。是有界实际缺口，不是本合同实施结果；见 [完整账本](../../../conformance/ownership-contracts/coverage-checklist.md)。

## 2. 唯一授权边界

- 普通 Unit，原同源同词法 frame，恰两个循环前不变 owned outer 和一个每轮生灭的 carrier。两 outer 在整个循环内不读取、不移动、不赋值、不借出、不重绑定；无第三根、同轮 peer、回调、额外 loan、escape 或其他显式出口。
- 复用现有普通 while、complementary split、真实 typed guard。仅裸 Break 真臂退出实际当前循环；假臂和自然落尾接原下轮。不要把 Break 降为 Return、伪造额外退出、把同代 outer 当 fresh peer 或从名字、相同类型推定身份。
- 实际 sink 移交的 carrier 由接收者退役一次；保留的 carrier 在真实本轮出口恰好退役一次。Break 与自然最终退出之后仍保留原两 outer 同一生成代；原循环后读取与词法清理 younger → older 均实际执行。零轮不得制造 carrier。不得在 Break 处提前析构任一 outer。

## 3. 分层与验收（尚待实际执行）

- Phase 3：复用 certified two-outer Continue 及 single-outer Break 的真实 planner 形态，封存原 split、guard、实际 Break 以及正常边前后同代根、有效 carrier 清理与独立两个 post drop；不改变普通清理或以空 pending 推定实际证据。缺失、额外动作、冲突/错源、错代及任一 outer 活 loan 均 fail closed。
- Phase 4：消费真实密封计划，按来源、guard 极性、真实 Break 终结器/目标、自然边、两根独立物理 slot 和实际 drop ordinal 机械 Refine；保持原 SSA/LLVM 校验和其他路径 guard，不引入运行时 flag 或 ABI。两布局确认实际普通 Refine 路由，不把兼容产物算作迁移。
- 公开 Single/Project：零轮、移动及保留 Break 原样组合逐项 check/build/run、精确 stdout、空 stderr，确认无提前 outer Drop、无重复 carrier Drop。两个外层分别移交后复用的 L0131 负控首个真实错误及无产物；错源、错代、错出口、第三根及借用组合仍拒绝该窄凭据；既有 Return、Continue、单 outer Break 邻控按受影响边界定向验证。

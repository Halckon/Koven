# SPEC-1450：LP-01 两个不变外层 owner 的 common-tail Borrow 与 guarded Continue

> **性质**：实施合同 · **状态**：approved · **读取时机**：实施和验收本有界 E2/E3 切片时 · **唯一真源**：本实施范围与验收，语言语义以现行 Guide 为准

| 字段 | 值 |
|---|---|
| 状态 | approved |
| Goal ID | `KOV-P4-1450` |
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

闭合两不变外层 owner 及每轮 fresh carrier 的现有有界 Continue，在互补 split 合流后、实际原 guarded Continue 前，仅一次对 older 的同步短 Shared root-place Borrow，准确交付正常结束及清理。

## 1. 已发生证据与范围

原 [lp01_two_invariant_outer_fresh_carrier.ko](../../../conformance/refine-extended/pending/lp01_two_invariant_outer_fresh_carrier.ko) 的两 owner、fresh carrier、互补消费、状态更新、guarded Continue 及后置读取均不变；在互补 split 后、原 guard 前的 common tail 仅加原同步 show(older)。已有关联单 outer common-tail 与双 outer Continue 生产基础，不代表本组合已闭合。

独立 ignored FE 诊断 6f9e70b0 在 future-only 8ed7c9db **1/1 仅诊断成功**：两布局观察真实 Shared older S8、call e39/arg e38、ResourceLifetime e36 deferred；无公开 End/root Drop/paired receipt，UNRESOLVED。负控实际首个 L0131 478..483。日志 SHA-256 c3335f0360aaedbacece19c09718b1bc3bbdcfebc1aaf915c5ab2d0bc1ec3478。见 [完整账本](../../../conformance/ownership-contracts/coverage-checklist.md)。这些具体 ID 只属于旧观测，不是生产常量。

## 2. 唯一授权边界

- 恰两个同源同 frame、原生成代不变的循环前独占 val outer 和一 fresh carrier；仅一次已认证的普通直接同步 Borrow Unit call，实际 Shared root-place 必须指向 older（非 younger、field/element、临时、同类型错根），使用原 typed 实参映射及真实 callee。该调用位于 split 合流后的共用尾部、原 guarded Continue 之前，loan 必须于其实际正常 CallReturn 结束。
- 不允许第二 Borrow、别名/长期借用、捕获/回调、跨调用 escape、重绑定/写入/移交 outer、其他循环内 outer 读取，或第三 outer/peer。没有 Break、Return、传播、嵌套控制及新的出口；guard 真假边及正常退出仍为原形态。
- carrier 移交/保留、每轮实际普通退出的原清理不改；两 outer 穿越 guard/Continue/自然 header 同一生成代，不能以 common Borrow 生成额外所有者或提前 Drop。正常退出后原读取及 younger → older 退役；零轮没有 common borrow 或 carrier。

## 3. 分层与验收（尚待实际执行）

- Phase 3：结合现有双 invariant outer 正常/Continue 证明和单根 common-tail 短 loan 机制，记录真实 checked 注册/实际 pending 移除和正常 EndCallLoan，校验原 source/arg/call、owner generation、实际路径及两个 post drops。不得从 end_span、空 pending、类型相同、旧 test-only trace 或旧一根 receipt 猜测实际事实。
- Phase 4：在真实密封两根+短 Borrow 事实下独立校验原 typed callee/operand、较老根的真实 physical RootPlace/Shared loan、CallReturn end 与 guard 的严格先后；两个 invariant slots 和 carrier 保持独立，原 Continue/backedge/normal cleanup 守卫不变。普通 Refine/SSA/LLVM 正常校验，不改 ABI、无通用多根放开。
- 两真实 Unit 源布局和公开双入口：原样零轮/移交/保留、guarded Continue 与自然落尾逐项实际正例，精确 stdout、无重复 Drop、每轮真实 call loan 先结束，最终后置双根读取逆序退役。保留真实 L0131 及错误根、错误调用/位置/loan、重复或缺失 end、额外 Borrow、Break/Return/额外 root 负控，不把诊断成功当 native 支持。

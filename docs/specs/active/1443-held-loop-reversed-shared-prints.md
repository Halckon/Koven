# SPEC-1443：Held 循环内两个独立 Shared print 的反序短借用

> **性质**：实施合同 · **状态**：approved · **读取时机**：实施和验收本有界 E2/E3 切片时 · **唯一真源**：本实施范围与验收，语言语义以现行 Guide 为准

| 字段 | 值 |
|---|---|
| 状态 | approved |
| Goal ID | `KOV-P4-1443` |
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

迁移已知合法的 Held-in-loop 反序打印组合的实际 Compatibility 路由，保持原 runtime 输出、纯内存 owner 与短 loan 边界。不新增语义。

## 1. 已发生证据与范围

复用 [held_inside_gate.rs](../../../crates/lang-codegen/src/ssa/unit_lower/compatibility_census/shadowed_debug/held_inside_gate.rs) 与 [held_loop_print.rs](../../../crates/lang-frontend/src/ownership_checking/compilation_unit/dataflow/drop_planner/owner_transport/tests/held_loop_print.rs) 的原函数：循环外 held 是单一 String 字面量 owner，原固定一元素字面 Array 迭代、原 no-else guard；两条原本同步的 println(label)、println(held) 仅互换为 println(held)、println(label)，原循环后 println(held) 及后续语句不变。

历史 352d04f1 反序两布局实际 Compatibility、SSA/LLVM 通过；10a366a6 反序独立真实 Project 同一对象 f Compatibility、main Refine（1/1、0 未分类），精确 20 字节 stdout：outer、loop、outer、34 各一行；原顺序 2 Refine/0 fallback 独立分账。参阅 [当前账本](../../../conformance/ownership-contracts/coverage-checklist.md)。先前原顺序的正常短 child loan 结束证据已存在；反序缺口不可由此推定已迁移。

## 2. 唯一授权边界

- 同一既有普通函数、固定一字面 Array、同一确切 no-else guard、单一外部 literal String held；只有两条独立同步 Shared print，actual held root-place loan 先、actual 当前 provider label loan 后。不能将两个同类型 loan 混为同一来源、从 guard 名称/空 pending 推定结束，不能改变元素/holder 来源。
- 每个调用完成各自实际正常 loan 退役，再进入下一阶段；不得提前释放 held、提前结束另一个独立 provider loan，或重用已结束 loan。保持真实 provider 独立耗尽及原 held 在循环后被读取、原 suffix 唯一 Drop；非 guard 路径不能新增输出或 loan/owner Drop。
- 不含额外调用/输出、额外 capture、重新选 provider、额外借用或读取、写入/移交、赋值/alias、其他 guard/else、额外 Array 元素、循环退出、一般循环或 callback/escape。

## 3. 分层与验收（尚待实际执行）

- Phase 3：复用已有 held literal 局部根与 provider 的正常短 loan 机制，分别核真实源、checked 实际 loan、pending 注册及真实移除，原 CallReturn end 顺序、实际 owner 存活及 suffix row。缺失/冲突/跨源、同类型错根、错 call/argument、重复/虚造 end 均拒绝窄凭据。
- Phase 4：独立 authenticate typed 两个 Print 与真实物理 root/loan、guard 极性、先 held 后 provider output、对应 end 顺序、原 provider 真实耗尽和 held suffix 唯一 Drop；两布局严格普通 Refine、SSA/LLVM，不能凭相同 stdout 判 route。保持原顺序正控及其他形态当前限制，不扩大门禁或改变 ABI。
- 公开 Single/Project 正例与实际 Project 同对象入场、路由、精确 stdout 与正常退出；原顺序邻控保留、额外输入/第二 held 借出/错根/缺失、重排或重复 ends 等负控不获该窄凭据。反序合法 fallback 是旧证据控制，不在本实施真正通过之前改称已经 Refine 或删除。

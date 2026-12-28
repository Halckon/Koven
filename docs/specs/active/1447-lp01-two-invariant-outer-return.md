# SPEC-1447：LP-01 两个不变外层 owner 与 fresh carrier 的裸 Return

> **性质**：实施合同 · **状态**：approved · **读取时机**：实施和验收本有界 E2/E3 切片时 · **唯一真源**：本实施范围与验收，语言语义以现行 Guide 为准

| 字段 | 值 |
|---|---|
| 状态 | approved |
| Goal ID | `KOV-P4-1447` |
| 所属 Phase | Phase 3、4（消费既有 Phase 2 typed facts） |
| 语言规范 | 批准时 Guide v0.100；现行 [Guide v0.101](../../guide/README.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md)；本窄合同不随新增语言能力自动扩大 |
| 批准依据 | 2026-12-26 用户明确批准该窄内部实施合同；经独立 FE/CG 审阅的精确草案 `9a0a2ec7044c4497bf07fc13bb683132150025a8`；不授权其他形态 |
| 前置 Spec | [SPEC-0341](0341-shared-lowering-core.md)（既有统一管线）；[SPEC-0943](../../archive/specs/0943-conditional-resource-observation.md)（既有资源清理边界） |
| 前置 ADR | 无 |
| 关联 ADR | [ADR-0032](../../adr/accepted/0032-ownership-refinement-layer.md) |
| 阻塞项 | 真实正例现仍被拒绝；需封存原真实证明、机械 Refine、严格正负测试、正式门禁及交付 |
| 影响范围 | `lang-frontend`、`lang-codegen`、`lang-cli` 定向验收 |
| 语言语义变更 | 否。不修改 Guide、公开语法、ABI、诊断或原普通规则 |

## Goal

使原循环的两个不变外层 owner 与 fresh carrier 在零轮、移动或保留轮裸 Return 路径下保留准确清理，双入口按实际 stdout 验收。

## 1. 已有规则与本次实际缺口

[Guide 08 的 deinit](../../guide/08-class-family-members.md) 和 [Guide 10 的词法逆序析构](../../guide/10-ownership-borrowing-drop.md#双轨析构策略纯内存与资源类型) 已定义资源变量的实际词法退役和显式移交，不需新增语言语义。本候选只讨论实施层跨控制边的证明闭合。现有 `MixedLoopTransfer::Return` 已覆盖无外层 owner 的有界 fresh-carrier 裸 Return；一个不变外层 owner 的 Continue/Break、两个不变外层 owner 的 Continue 已有单独的生产凭据与回归。它们不是本次 Return 组合的既有权限。

冻结输入：[lp01_two_invariant_outer_fresh_carrier.ko](../../../conformance/refine-extended/pending/lp01_two_invariant_outer_fresh_carrier.ko)，源码 SHA-256 `cf150d034cdad840f398aecb6346425e20071ce0d7ebebdca6ee4a6eedea2d3d`。`work` 的 `older`、`younger` 在循环前分别声明为不可变独占资源；每轮形成一个 fresh `item`，按 `take` 移交给实际 `sink` 或继续保留。唯一改动是在已有 `if (i == 3) { println("jump"); continue }` 中用裸 `return` 代替 `continue`；guard `i == 2` 和 header `i < 0` 分别用于移动/零轮的对照。其余声明、条件、输出和后置读取不变。

实际证据（本地不同树分账，不是交付 main 或新能力）：

- `63de98bfcb19f3e7cb6a18b9466581f47fec4654` / tree `0ceb64e1e58521cf81e989e3fd00f058811ac3a8`：零轮、移动轮 Return、保留轮 Return 三个原样变体共六个公开 Single/Project 入口，check 都 EXIT2、Single build EXIT2 / Project build EXIT1，均为 `ownership analysis contains deferred codegen facts`，无可执行产物及构建临时文件，无 native 执行；诊断严格失败 EXIT101。日志 SHA-256 `4c214f00f3b7ad2fc39a8eb26edc8c921e48a0c421a97c6e8c17fbb032aa937c`。
- `9a78772deab056ab0900602601230294fb1394b1`：两个外层 owner 分别移交后立即在 Return arm 内读取的实际 L0131 负控，Single/Project check/build 均通过错误位置、无可执行产物及构建临时文件断言（日志 SHA-256 `a832af7d21710ff4b3a47561e3ea9a4a7c03be3e8596e7ce088fda9430561a86`）。此处“通过”仅指正确拒绝，而非正例准入。
- `fa633ab8aebf653c29e4fc19c37ba71b0bca6049` / tree `67b52f8afd047a139ea0f13228260021b47e2fc8`：私有真实 planner 诊断 `original_two_outer_return_records_actual_first_prepared_transfer_refusal` EXIT0，两种 Unit 源布局，Continue 对照 `gates=[(Continue,false)], watches=[true], plans=1, proof=true`；三个 Return 变体均 `gates=[(Return,true)], watches=[false], plans=0, proof=false`。Return 实际 raw drop 流按原序包含 `(ControlTransfer(e52), younger S9, origin260..267)`、`(ControlTransfer(e52), older S8, origin224..229)`，以及同两根按同逆序在正常 function-body `AfterStatement(stmt30)` 的两行。实际发布 `ResourceLifetime` deferred e36、`drops=[]`，不从 raw 行推定已存在 receipt。该图中 carrier S12、loop condition e24、split e36、guard control e53/condition e48、jump e52 都是这一实际分析的身份，不是生产常量；两布局直接认证实际源码/根/作用域。无运行期执行。日志 SHA-256 `102600107f3817df820573a9fd77c4bfab52334692030e051fd679b52debe765`。

首拒绝已实测定位在 `fresh_loop/outer_observation.rs::Probe::checked` 对 Return 的 transfer guard 拒绝；非空 preheader 无普通无外层 owner 的替代凭据。仅改 `Continue|Break` 判断不足：`Watch`、`transfer`、`pending`、`MixedLoopOuterPending::seal` / `seal_outer` / `validated_plan_with_invariant_outer`、CG `InvariantOuter::checked` 均含既有边及单一 post drop 限制；当前普通 Refine Return 先执行 `finish_return_drops()`，混合 carrier 最后在 `emit_mixed_loop_transfer` 清理。若直接放行，会有把 fresh carrier 清理排到外层资源之后的风险。

## 2. 待批准的唯一有界范围

| 固定条件 | 允许的证据 |
|---|---|
| 函数、资源、外层根 | 普通 Unit function；同一真实源、同一词法 frame，两个先后声明的 `val` 外层资源；与每轮独立 fresh carrier 具有区别明确的 symbol、declaration、formation、origin、generation。复用既有 source/typed construction、resource 和 scope 验证；不以类型相同或名称匹配代替身份。 |
| 循环和控制 | 现有有界普通 `while` 及真实 typed condition/guard，真实两臂 complementary carrier 移交/保留，guard 的唯一明确 Return；仅 `return` 无值且函数返回 Unit，实际 split 两条继续臂合流，guard 真臂裸 Return 终止/假臂走原自然边，原 header/lexical exit 不变。复用已有 scalar guard 证明；不扩大其支持运算。 |
| 外层作用域 | 两根在循环体内不读取、不移动、不写入、不借出；没有额外 outer root、同轮 peer、回调、escape、交错控制、重绑定、传播或其他显式退出。循环正常结束仍走原始后置读取及词法清理。 |
| host | 复用已有真实 Single / Project mixed-loop intake 和同一 typed/unit/source 身份检查，不开放新入口、第三方 source、任意组合或默认条件绕过。 |

不变的清理语义（以下是未来正例的目标，不是已实现行为）：

- fresh carrier 已被实际 `sink` 消费：由 `sink` 退役一次，当前切片只保留已认证 empty carrier，不再析构已移动资源；未消费：在本轮实际退出之前恰好退役一次。
- 普通自然边/下轮 header：仅本轮 carrier-or-null 的实际义务完成，两个原外层所有者的相同代仍活跃、未被下轮重新分配；正常 header 退出函数后序读取，再在原词法结束 `younger → older`。
- 真正裸 Return：本轮 retained carrier（或已移交的 null/empty carrier）先完成条件清理；同一物理 Return 路径仅两个真实外层 owner 的 `younger → older` 清理，再 Return。不会执行后续迭代、循环后读取或 post lexical drop。两个退出点互斥并各自认证，不是两个析构发生在同一次动态路径上。

## 3. 最小实施分层与禁止捷径

1. **Phase 3 / 原始 planner 事实：** 复用 `outer_observation::Probe` 的 `begin`、`split`、自然边及现有 `Watch`。建立受限 Return 的真实 before-/after-cleanup 观察，不重跑或改变原始 drop planner；验证同一实际 guard/jump、same-generation outer pair、无活 loan、无额外动作，`drop_all(ControlTransfer)` 后状态为空且真实原始 `younger, older` 两行完整、原序、同点。该事实与自然边仍活的两个 owner、normal post drop 两行绑定。不能用 cfg(test) 的 trace 铸造生产权威，也不能把 raw 所有权发布缺口当作执行凭据。
2. **Phase 3 → 4 交付：** 以既有 sealed `MixedLoopPlan`/outer receipt 为载体，增加仅此 Return slice 的互斥退出证据。每根保存真实 Return 行和真实正常 `post_drop`，含 source/root/formation/origin/point/frame。自然边 ordinary actions 仍为空；显式 Return 的 ordinary actions 只能是实际逆序两外层行，不与 same-round peers 混淆。`seal` 与 `validated_plan` 逐条核对真实 row stream、唯一性、相同分析和完整 marker/consumer，失败撤销整份 receipt、普通 raw 仍 deferred。保留既有 Continue 单 post / Break 逻辑和 no-outer Return。
3. **Phase 4 / Refine → SSA：** `mixed_loop_input`/`InvariantOuter::checked` 独立再校验 source, actual typed guard, Return/normal row identities 与顺序；沿用现有 `LoopResourcePhase` 的 carrier 和真正 CFG，真实 preheader/header/continuation ValueId/RootPlace 不能借用其他根的证明。在 Return 实际块识别两条已经按原始普通账本发射的裸 Drop 指令及 owner slot，复用现有 `order_carrier_drop` 等已认证操作的有序清理机制，确保 conditional carrier 在 `younger/older` 之前；不要为通过 SSA 而把外层资源伪装成同轮 peer，不能增加或删除现有清理义务。正常边仍只有 carrier，后置 outer drop 仍按原证据。实际终结器必须是无值 Return，非 synthetic Goto、非错误 successor。无需新 ABI/runtime flag、无 verifier 放宽/兼容路由切换权威；不改变 source-plan/ordinary 协议以外的现有 C/B/Return 路径。
4. **宿主门禁：** 只让实际完整认证的 receipt 进入原 mixed-loop production gate，保留 Disabled、错误源、额外根、异常组合的拒绝。原 CLI/check/emit 不能靠固定语料名、额外声明或绕行入口变成已支持。

## 4. 实施验收（待执行）

- 私有两种真实 Unit 源布局：保持原真实 planner 分支/作用域证据，证明两 outer 原生成代、原有 carrier split/消失行、实际 Return 两外层 drop 和正常 lexical 两行，唯一 `ResourceLifetime` marker 仍可追溯到原始 split；最终必须发真正 sealed receipt，并在错误情况失效关闭。零轮、移动/保留 Return 的真实原样变体均检验。不要求静态 raw analyzer 在无 receipt 时谎报完整事实。
- Refine 两种布局：实际普通经 prepared mixed-loop 路线、物理 header/backedge/return/normal exit 与真实 SSA/LLVM verifier，通过实际 owner/callee/ValueId、branch polarity及两退出边完整身份复核，验证 carrier-or-null → younger → older → Return；后置读取/normal row 仍只在真实正常路径且逆序，不从 native 结果倒推 SSA。
- 公开 Single/Project：复用 `mixed_loop_two_invariant_outer_owners_retire_on_fresh_carrier_return` 原样三变体与 stdout 精确断言，零轮后置读取及逆序、移动轮 sink 后首次 Return、保留轮 fresh drop 在两个外层之前；真实 check/build/run、退出0、stderr 空；不要仅以私有诊断或者强制 route 代替。
- 必须保留 `mixed_loop_two_invariant_outer_return_cannot_reuse_either_moved_owner` 的实际精确 L0131 负控（两根、两入口、check/build、无可执行产物）；错误根、同类型错 source/generation、错误 guard/return 身份、互换/missing/duplicate/reordered cleanup 行、额外 root/peer/callback、loop 内 outer borrow/move/assign/read、非裸 Return、非 Unit 和不兼容 frame/typed 分析都必须在对应窄准入拒绝，不把普通未获凭据误当成语义许可。已合入旧 Continue 双 outer、单 outer Break 及无 outer Return 邻控按实际受影响接口定向保留，不重复不相关全部语料。

**批准边界**：仅启用上述有界既有语义的实施合同。先 FE 真实 receipt，再 CG 独立身份验证和精确清理，最后真实正负验收。原样证据缺口已定位，尚未实现；不推广其他多根/跨代际或相邻任务。

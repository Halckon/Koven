# SPEC-1493：BR-X02 同根普通词法派生借用后接只读游标

> **性质**：实施合同 · **状态**：approved · **读取时机**：实施和验收闭合普通借用链与现有游标顺序组合时 · **唯一真源**：本实施范围与验收，语言语义以现行 Guide 为准

| 字段 | 值 |
|---|---|
| 状态 | approved |
| Goal ID | `KOV-P4-1493` |
| 所属 Phase | Phase 4（机械认证既有 Phase 2/3 typed/ownership facts） |
| 语言规范 | 批准时官方 main `6669b4dde0e37ebbe48917d18a278c57de62f101`、Guide v0.103；本独立候选原基线为 v0.101；后续合流保持上游现行 Guide。复用 [Guide 10](../../guide/10-ownership-borrowing-drop.md#只读游标) 的既有单根冻结规则，不启用新语言语义 |
| 批准依据 | 2026-12-27 21:10 SGT 用户批准 BR-X02 这一下述窄内部组合，不授权其他来源或任意游标共存 |
| 前置 Spec | [SPEC-1381](../../archive/specs/1381-readonly-borrow-var-cursor.md)（已交付只读游标及显式边界）；[SPEC-0341](0341-shared-lowering-core.md)（统一管线） |
| 前置 ADR | 无 |
| 关联 ADR | [ADR-0029](../../adr/accepted/0029-ordinary-borrow-result-continuation.md)、[ADR-0032](../../adr/accepted/0032-ownership-refinement-layer.md) |
| 阻塞项 | 普通 source gate、真实物理归根/词法退出、公开双入口正负与正式门禁独立实测 |
| 影响范围 | lang-codegen narrow preflight、lang-cli 定向回归；不扩张 FE 事实产生或其他路线 |
| 语言语义变更 | 否；不改 Guide、公开语法、ABI、opcodes、runtime 或现有游标换绑机制 |

## Goal

仅解除一个已合法同根的普通 `borrow val` 父子词法闭合后，再启动现有 direct-place `borrow var` 游标的组合预检拒绝；保持两组真实借用互不跨越存活期，不增加通用借用来源或新物理机制。

## 1. 有限证据与基础

[SPEC-1381 §6.5](../../archive/specs/1381-readonly-borrow-var-cursor.md#65-实现结果与显式边界)
记录同函数普通 `borrow val` 派生链与游标的旧预检 UnsupportedNode 边界；其原 nullable 示例仍待原样复测。
本组合实际 probe 刻意使用非空 `list.branch`→`a.child` 独立 lexical block 后才创建 `borrow var cur = list.head`，
`while (cur != null)` 内只读观察字段和 `cur = cur.next`，循环后唯一 `consume(list)`。它既不重写原历史形状，也不是
[SPEC-1491](1491-cursor-direct-borrow-call-rebind.md) 的 BorrowCall 换绑。

使用已推 PR [#999](https://github.com/Halckon/Koven/pull/999) 的 `f94507f73aad93dd55bb5044d95a016ec7ce55cd` 编译器，实际相邻
probe 源码 521 B，SHA-256 `2bd9bd84721631153d8755295d791d779e09be2f001bddffd665023c5670936f`，Single/Project check 均0，
build 2/1 `UnsupportedSource: UnsupportedNode`；无 stdout/artifact/残留、未运行 native 或实际路由。
共享五项首门禁结果 SHA-256 `8b452fcf1eaf88eec2b969696e3b593307eeb6df7fa7408db85933b5a9aae50c`；见
[残余核销清单](../../../conformance/ownership-contracts/residual-composition-checklist.md)。
源码候选 `31b264e29543b79937d43a4426f314044d2b6b5e` 仅供本范围审阅，独立 test-only donor
`6c6956b2c32d0b32a76a1da7dee9dd27cd89402f` 已静审，均尚未实际验收，不计作支持。

## 2. 唯一授权边界

- 同一 ordinary callable、唯一已形成 MoveOnly local root、单独 lexical block 的两个 ordinary immutable `borrow val`
  和一次只读观察。a 从根拥有存储具名非空字段形成，b 从 a 的实际具名非空子字段形成；真实 FE `b.parent == a`、
  `b.origin == a.origin` 为 canonical parent lease，不能伪造更深的 place/loan。核同 source unit、实际 binding/marker、
  distinct exact typed field 及 declaration identity、实际 root formation、unique Shared lease 与 parent/child source。
- 真实 b、a End 在该 block 观察后按 child→parent 唯一 lexical cut 结束，并在后继 cursor marker 前；只有实际 b
  可由已认证 proof 通过旧预检，a 和 cursor 继续各自现有 admission/lowering，不以 Map 专用 gate 冒充普通字段。
  防止 missing/duplicate/ambiguous rows、错 source/root/field、未结束借用或其他可变权限进入窄准入；索引一次，不逐个
  借用全 Unit 重扫，不弱化普通 borrow guards，不新增 FE receipt 或一般任意 CFG 规则。
- 后继 `borrow var cur` 从同一 root 的独立 nullable field 形成，原 `while (cur != null)` 内只含一次已有同步只读字段
  观察及 `cur = cur.next` 的已有 direct-place rebind，真实非空条件、实际 Shared root 及 cursor rebind source 必须一致，
  `source_loan == None`。循环保留原两次真实 SharedLoanRebase 与实际旧/临时 loan 退役，最后实际 cursor end 和 root end
  先于同源合法 owner consumption；复用现有物理 lowering、ABI 与泛型 verifier，不新增 opcode、runtime 或 Guide。
- 不允许新增活 borrow 跨入循环、同根另一个 cursor、其他 root、BorrowCall/初始化或跨层 rebind、写入/移动、不同借用根
  汇合、返回/存储/逃逸、任意分支/跳转/嵌套控制流、捕获或其他 owner-consuming 副作用。原历史 nullable 例、额外观察、
  任意更深链等形态仍须独立合同与证据；不是本次自动放行范围。

## 3. 实际验收（要求与后续证据）

1. 原样源码两布局取得真实 FE parent/canonical root lease、typed field/path/ordinal 及 exact b→a lexical ends；
   actual direct rebind no source loan、nullable comparison and narrowing、root eventual Move delivery。对照旧 L0135
   （在 b 活跃期间消费同 root，真实 source span 及无产物），保留额外数据、错源、借用逃逸、其他旧未支持形态。
2. 两布局 ordinary Refine（非 forced route），实际 verified SSA/LLVM；物理 field loan 真实 parent→child→child End→
   parent End→root End，再形成 cursor head/root loan。实际赋值处两次 `SharedLoanRebase`：首条消费实际 next field loan，
   保持真实 root，真实 nullable implicit view 和 old cursor generation；source/old ends 后第二条使用首条实际 result
   写回，再 End 临时 next。所有真实前驱输入覆盖 initial/rebound producer；在循环真实退出逐次结束 cursor/root，核原 owner
   直接消费或 `RootPlaceTake` 的实际 source/place/result/真实顺序后消费，不从相同类型、空 pending 或名称推断事实。
   错根、错误源、重排/省略 ends 不应通过该窄证明；静态 oracle 不代替真实验证。
3. 公开 Single/Project check/build/run 原形，stdout 精确 `9\n1\n2\nconsumed\n`、exit 0、stderr 空；对照 L0135
   精确诊断并无 artifact。真实 Project 对同一对象验证 source/route/最终结果，若尚不能形成对象应记录首个真实拒绝。
   与原 SPEC-1381 和 SPEC-1491 邻控分账，不重复统计旧结果。
4. 仅在实际正负、SSA/LLVM、受影响格式/行数/依赖/Clippy/workspace 与普通 CLI build 等交付门禁完成后记录实现通过。
   原始历史或 ignored 探针不计通过；D10 其余 Compatibility 消费者及 SPEC-0341 仍开放。

本次批准的是有限内部实施，独立于 1491/1492 和 #999 主批；原始候选当时未验收，未启用新语义或交付。

2026-12-28 SGT 本地后继 `2c209f02f4dec089f9c8460a3fcb8d683f678d80` / tree `eb78be77c11d6b1df6d54e9196dc3898444d5da9` 已实际通过本组合的真实 Project 同对象观察1/1：521 B 原样源码加 package 后 Basic，实际 main→consume 两实体均 Refine，2 Refine/0 Compatibility/0 未分类，object11752 B→executable35432 B，exit0、精确15 B stdout、stderr 空。结合既有普通两布局 CG1/1、公开正负2/2（L0135），补齐本窄组合的 Project 路由证据；各次证据分账，详见 [所有权账本](../../../conformance/ownership-contracts/coverage-checklist.md#2026-12-28-sgt-本地-lp-x03lp-x04-与-br-x02-定向证据)。未执行本后继的全量交付门禁、未合入主干；历史 nullable 原样及其他借用组合依然不在本次核销范围，保持 approved/active。

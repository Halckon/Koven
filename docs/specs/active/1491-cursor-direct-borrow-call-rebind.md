# SPEC-1491：只读游标的有界直接借用调用换绑

> **性质**：实施合同 · **状态**：approved · **读取时机**：实施与验收本有界游标换绑时 · **唯一真源**：本次内部实施范围与验收；语言语义以现行 Guide 为准

| 字段 | 值 |
|---|---|
| 状态 | approved |
| Goal ID | `KOV-P4-1491` |
| 所属 Phase | Phase 3、4（消费既有 Phase 2 typed facts，不扩展语法） |
| 语言规范 | [Guide v0.101](../../guide/README.md)、[Guide 10「只读游标」](../../guide/10-ownership-borrowing-drop.md#只读游标)；语言规则已启用，本窄后继尚未验收 |
| 批准依据 | 2026-12-27 19:16 SGT 用户批准下述单 Borrow 形参与实际字段返回证明的窄实现 |
| 前置 Spec | [SPEC-1381](../../archive/specs/1381-readonly-borrow-var-cursor.md)（既有语义与显式实现缺口）、[SPEC-0341](0341-shared-lowering-core.md)（统一管线） |
| 前置 ADR | 无 |
| 关联 ADR | [ADR-0029](../../adr/accepted/0029-ordinary-borrow-result-continuation.md)、[ADR-0032](../../adr/accepted/0032-ownership-refinement-layer.md) |
| 阻塞项 | 真实 checked source、可证物理归根/结束顺序、普通 Refine/SSA/LLVM 和公开双入口正负验收 |
| 影响范围 | lang-frontend、lang-codegen、lang-cli 定向验收 |
| 语言语义变更 | 否；不改 Guide/公开语法/ABI、不扩展其他 BorrowCall。本批准不等于实现、默认支持或合入 |

## Goal

使已定义的只读游标能沿原单根存储，用一个静态确定的普通 Borrow 函数取得其字段 loan 后换绑。
保持游标、归根及清理顺序，不以接受一般借用调用为目标。

## 1. 当前缺口与可复用基础

[SPEC-1381 §6.5](../../archive/specs/1381-readonly-borrow-var-cursor.md#65-实现结果与显式边界) 已记录
`cur = next(cur)` 与借用调用初始化前端接受、codegen 报 UnsupportedNode；Guide 10 仍要求单根、
整根冻结、先求值右侧并建立新 loan、后结束旧 loan。归档原范围、验收与限制均不改写。

现有 [ownership_borrow_cursor.rs](../../../crates/lang-frontend/tests/ownership_borrow_cursor.rs) 的有界 FE 形状：

```kotlin
fun next(node: Node): borrow Node? from node = node.next
fun f(list: List1): Unit {
    borrow var cur = list.head
    while (cur != null) { cur = next(cur) }
}
```

此示意使用该测试原有 Node/List1 声明；冻结实际测试 fixture、类型与调用身份，不能按名称或同类型识别。
现有 cursor direct-place 换绑已实现；本地 cfb09df4 的
[Refine cursor builder](../../../crates/lang-codegen/src/ssa/refine/build/borrow_cursor.rs) 和
[subset field](../../../crates/lang-codegen/src/ssa/refine/subset/field.rs) 仍拒有实际 source loan 的换绑；
[SSA rebase 校验](../../../crates/lang-codegen/src/ssa/verify_ownership/loan_rebase.rs) 对一般 BorrowCall 不给予投影归根权威。
复用原 BorrowRebindFact、checked BorrowReturnOrigin、实际直接调用和既有 SharedLoanRebase，不复制原游标或引入另一后端。
上述是历史归档及当前源码对账，尚未取得本后继的实际通过结果。

## 2. 唯一授权边界

- 仅原已建立游标的赋值换绑，actual RHS 是已静态解析的普通直接调用，唯一形参是 Borrow，
  唯一真实实参是当前游标或其已有合法非空视图；不含 declaration 初始化、额外实参、间接/函数值/泛型擦除、
  extension receiver、外部不透明函数或新调用约定。
- 返回来源合同必须是该唯一形参（Parameter(0)）。逐一证明实际可达正常 Return 的物理 loan 由该真实
  formal 沿已有拥有存储字段链产生，字段/根/source/generation/loan 身份完整；不得以声明、同类型、
  名称、角色或任意 BorrowCall 结果推定归根。其他来源、缺失证据和无法闭合的控制边仍拒该窄入口。
- 现有整根共享冻结及原单根合同不变。右侧调用、正常返回、建立新 loan 和物理 rebase 期间旧 cursor loan
  保持真实活跃；新 loan 归回同一原拥有根后，按实际依赖顺序（子先父后）退役调用相关 child/旧 cursor loan，
  每个恰好一次，其他仍活的独立借用不得被结束。原合法空 payload、零轮、真实回边/退出语义不变。
- 不开放其他 BorrowCall 投影、临时或跨根来源、任意多借用/multi-owner、不可归根的留存 child、
  纯 borrow val 派生链组合、传递/逃逸、游标捕获、额外写入/别名放宽或公开 ABI/Guide 变更。

## 3. 分层与验收（待实际执行）

1. Phase 3：消费原真实 checked BorrowRebindFact、实际 RHS/source loan call+argument、source root、全部
   BorrowReturnOrigin 条目、唯一 typed formal/目标及真实调用结果；保持原普通 FE 错源、整根冲突和
   结束语义，无事实、同型错来源/形参、多余 loan、缺失/多余 return row 不得铸造凭据。
2. Phase 4：Refine 严格按上述符号及原 source 计划识别，不把一般 BorrowCall 变为可归根；
   SSA verifier 独立核该实际 callee entry/formal 与每条可达正常 Return 的拥有字段链，认证 caller
   具体 BorrowCall、实参/结果 loan、真实 rebase 根与活跃旧/child 关系，检查实际 new→child/old ends
   次序及互斥退出、同源单根。缺失/错源/错目标/重复结束或其他 BorrowCall 路径 fail closed。
   保留旧直接 place rebase、原一般 verifier guard、SSA/LLVM 后端和现有 ABI。
3. 两 Unit 源布局与公开 Single/Project：原直接调用换绑、零轮、多个节点、原有合法 nullable/回边与正常退出
   的准确 native 输出/资源释放；真正普通 Refine/SSA/LLVM 及真实物理 rebase 和 loan end 逐条核对。
   原直接字段换绑及 §6.5 其他限制按实际受影响交界定向保留。
4. 原 L0162 不同根、L0135 根修改/移交/独占借用及右侧活旧 loan 冲突、L0134 取址/复合赋值、L0131
   已移动来源拒绝；同类型间接/多实参/错误 formal 或来源 return、无实际证明、错序/遗漏/重复 child 或
   old end、提前结束旧 cursor、初始化调用与其他 BorrowCall 等，明确保持对应窄 gate 或 verifier 拒绝。
   不将正常前端接受、诊断、静审或手工 SSA 变异成功误作原生支持，未实际通过不变更 done/Guide。

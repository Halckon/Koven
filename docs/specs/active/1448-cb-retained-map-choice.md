# SPEC-1448：CB-01/CB-02 预绑定选择回调的重复 Map 同步调用

> **性质**：实施合同 · **状态**：approved · **读取时机**：实施和验收本有界 E2/E3 切片时 · **唯一真源**：本实施范围与验收，语言语义以现行 Guide 为准

| 字段 | 值 |
|---|---|
| 状态 | approved |
| Goal ID | `KOV-P4-1448` |
| 所属 Phase | Phase 3、4（消费既有 Phase 2 typed facts） |
| 语言规范 | 批准时 Guide v0.100；现行 [Guide v0.101](../../guide/README.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md)；本窄合同不随新增语言能力自动扩大 |
| 批准依据 | 2026-12-26 用户明确批准该窄内部实施合同；经独立 FE/CG 审阅的精确草案 `6acf9de8d07c19ce049a8845337d756df2cec202`；不授权其他形态 |
| 前置 Spec | [SPEC-0288](../../archive/specs/0288-map-native-execution.md)（已完成同步 Map callback）；[SPEC-0341](0341-shared-lowering-core.md)（既有统一管线） |
| 前置 ADR | 无 |
| 关联 ADR | [ADR-0034](../../adr/accepted/0034-refine-closures-and-callable-views.md) |
| 阻塞项 | 真实正例现仍被拒绝；需封存原真实证明、机械 Refine、严格正负测试、正式门禁及交付 |
| 影响范围 | `lang-frontend`、`lang-codegen`、`lang-cli` 定向验收 |
| 语言语义变更 | 否。不修改 Guide、公开语法、ABI、诊断或原普通规则 |

## Goal

使原两个预形成具体 closure holder 的一次选择跨真实三处同步 Map withValue 调用保留同一 owner，命中调用、missing 不调用，维持 L0135/L0137 边界。

## 1. 范围与实测

现行 [Guide 07](../../guide/07-calls-lambdas-closures.md) 允许普通 borrowed closure 在当前 callable
内绑定、移动、作为 Borrow 实参同步调用，并限制捕获的 Shared loan 与 L0137 逃逸。
[Guide 12](../../guide/12-collections-destructuring.md) 的 `withValue` 只在命中时同步调用一次，
missing 不调用，callback 返回后恢复访问权限。已完成的 [SPEC-0288](../../archive/specs/0288-map-native-execution.md)
B4 是已有同步 callback 的契约，不是新增功能。[ADR-0034](../../adr/accepted/0034-refine-closures-and-callable-views.md)
维持 concrete closure owner 和 Borrow view 的区别：不得把不同 concrete owner layout 擦除成通用 owning 值。

本次只拟补 `runtime_constructor::prebound_map_callback_choice_is_lent_on_hits_and_misses`
（[原始测试](../../../crates/lang-cli/tests/native_cli/runtime_constructor.rs)）。原始输入：
owned 的两个 String 形参各形成一个只读捕获的普通闭包，通过 immutable `val selected = if (flag) onLeft else onRight`
选择一次，再以相同 Name operand 同步 lend 给同一个 Shared Map 形参的三个 `withValue`（0、1、2）。
每次保存 Boolean 结果并作普通只读输出判断，最后读取两个原始 String。没有闭包逃逸、跨 source 传递、重赋值、
新增函数类型或 runtime ABI。用实际公开的单文件和 Project 测试原样验收，不重写为三个独立 inline lambda。

### 1.1 已发生的证据（2026-12-26，均是本地候选，不代表 main）

- `9a78772deab056ab0900602601230294fb1394b1`：原始正例 native 单文件 build
  exit 2、UnsupportedNode；Project 正例尚未到达。原始两种捕获根提前移动负例（两入口）真实 L0135，
  未产物，测试通过。
- `fa633ab8aebf653c29e4fc19c37ba71b0bca6049` / tree
  `67b52f8afd047a139ea0f13228260021b47e2fc8`：实际普通 Unit gate 诊断
  `ssa::unit_lower::compatibility_census::cb_prebound_map::original_prebound_map_choice_observes_actual_gate`
  1/1 EXIT 0；MemoryDocument 和 Rooted 两布局记录一致。诊断成功不是行为支持。
- 证据日志 SHA256（正例 / 负例 / gate）：
  `30fb7715e8499830333853bb6cd854df44afebf9c37033b66524d9ef2c009a43` /
  `5429f83a48c344ad0febf963406d35757d1bca7a390d550b83e445be40a2b09f` /
  `0ca69d7243b8d97ef2745baae4b12dbd27d354e831e48e25548ff2a75aac93cf`。

两布局实际 SourceId/SourceUnitId 均为 0，visit span 0..572，body statement25，
split expr17、flag expr14、arms statement8/9；table S3、left/right S4/S5、
holder S8/S10、selected S11；lambda e6/e13 各有一个 Shared/Borrow capture（S4/S5）。
以下全是已经形成的真实型别/LoanFact，尚非实际物理 SSA 操作：

| 真实调用 expr / span | receiver / key / action expr | action span |
| --- | --- | --- |
| 22 / 312..340 | 18 / 20 / 21 | 331..339 |
| 32 / 390..418 | 28 / 30 / 31 | 409..417 |
| 43 / 471..499 | 39 / 41 / 42 | 490..498 |

三处均有 receiver Shared Place(root=S3)、key Shared Temporary 对应真实 key expr、action Shared Place(root=S11)
（无 field/element）；各自结束 span 属其真实 call。现有 `retained_alias_cleanup`、`conditional_alias_cleanup`、
三个 action 的 `callable_origin` 和 `map_callback_choice` 都未发布。
实际第一处被访问的规划 gate 是 call22 的 `freeze-origin-rejected`；实际 UnsupportedNode span 331..339
就是 `selected` operand，visit entry/Refine subset/route 及后两处 freeze 未访问，completed 集合空。
尚未实测真实 holder BranchEntry drop、selected 最终 drop ordinal、实际短 loan-end 次序或 SSA/LLVM；
不能从已见 span、LoanFact 或源文字推定这些 cleanup 行已经就绪。

## 2. 已有可复用设施（不是已支持组合）

- 前端 `dataflow/callback_prefix.rs::map_callback_site` 与 `drop_planner/callback_prefix_cleanup.rs::sealed_map_choices`：
  仅 inline 尾实参 If/lambda，实际 Shared temporary loan、CallReturn flat temporary 和两个形成源。
  它按本次调用退休该临时闭包，不能当作保留的 named holder。
- 前端 `dataflow/conditional_alias/retained.rs` 及 `drop_planner/conditional_alias_cleanup/retained.rs`：
  已经能认证两预形成 holder 的选择、未选 holder 的真实分支退休、选中 holder 跨普通同步调用保留、
  两捕获 root 延续以及最终真实 flat chosen drop。现有窄 matcher 要求本地构造 root、一个或两个 direct
  callback consumer，不识别本例的 owned 形参、三次 Map Boolean 结果。
- 规划 `ssa/unit_plan/callable_instances.rs` 的 inline map choice 需要 `(call, action, action)`，
  否则调用 `origin(action)`。后者只接受有唯一已认证来源的 concrete callable 或已有 incoming view。
  本例正好缺少共同证明，不能为 S11 任意选某个 lambda token、伪造单一 origin 或跳过校验。
- Refine 的 `build/conditional_alias/retained.rs` 已有一次选择、分支内保持 concrete holder 和有限
  后续调用的机械路径；`build/map.rs` 与 `build/map_choice.rs` 已有真实 MapWithValue 同步 slot 调用。
  现有 plain MapWithValue 接受 concrete callback loan，非拥有擦除值，不需要新 ABI。

## 3. 已批准的有界内部合同

### 3.1 所有权阶段：先观察，再封存

复用既有 conditional alias 的 capture、holder、分支和实际 row 认证逻辑，添加独立窄 subtype/receipt；
实际名称由实现审阅决定。不改正常 callable origin 或普通错误准入，不复用 inline temporary receipt 冒充。
候选只允许本 fixture 所需的结构（独立具体函数/类型身份，禁止源名称、数字 ID、固定字节 span 白名单）：

1. 同一普通非泛型 callable 中两个 distinct Owned String 形参、一个 Borrow Map<Int,String> 形参、
   一个 Borrow Boolean 选择形参。两个真实 immutable holder 各自只含一个 Shared/Borrow 捕获，
   指向 distinct 实际 Owned 形参，实际形成及其类型一致。
2. 真实 immutable selected 初始化 If：条件读该 Boolean、真/假各引用不同 holder、无副作用或提前退出；
   选择后原 holder 无别用，selected 无其他别名/赋值/跨 scope/逃逸或直接消费。
3. 三个真实 MapWithValue descriptor，same exact receiver root、各自完整的 receiver/key/action Shared loan、
   0/1/2 只是原始验收数据，不是准入凭据；窄形态可限定三个独立 Copyable Int literal key。
   action 是 same actual named selected Place、Shared function signature（Borrow String → Unit），
   正常返回和真实 call scope。三个 Boolean 结果各保存在唯一局部，只允许紧邻的只读判断和字面量输出。
   不允许新的调用副作用、额外 live owner/loan、receiver/key/action 跳转或不相关 CFG。
4. 在实际 ownership traversal 观察两分支的 holder 转移、未选 holder 的真实 BranchEntry 清理、
   选中者捕获根仍真实存活；在每个 call 返回观察真实三类 short loan 的结束及必要清理
   （Shared receiver 若已有 incoming loan，应证实借用边界而非结束其原始 loan）。
   每次返回不消耗 selected；前两次禁止 chosen Drop，最终 selected 只能由实际 ASAP drop point
   的唯一 flat row 认证。两根在尾部真实 read 及实际 cleanup row 必须保留。
   若这些实际 row/事件无法取得或与旧 proof 不同，先产生精确 raw diagnostic，再停下设计，
   不得用 `UnitLoanFact.end_span` 代替实际 loan end/drop 事实，不能创造 BranchExit 或 CallReturn。
5. 封存前同 scope/owner/formation/branch/source/call/loan/drop 身份独立认证，拒绝缺失/重复/冲突
   row 或未证明的路径。仅完整 normal ownership 产品发布；已有 L0135/L0137 或 unrelated deferred
   必须阻止发布。保持旧 inline Map choice、ordinary retained alias、owned/scoped callback 等相互排斥，
   不重用旧 subtype 的其他方式通行。

### 3.2 Unit 规划与 Refine/SSA/LLVM：仅机械消费上述证明

- Unit planning 按真实 source token、实际 formation/capture/source 身份冻结两个 concrete callable。
  仅这个 sealed subtype 所列三处 exact call/action 路由进入该专用机制；未认证的 Name 仍走原
  `origin` fail-closed。不修改 ordinary origin 或创建多个 layout 的统一 owned holder。
- 真实 `selected` If 只求值一次，与前端证明的 branch polarity 完全相同。两分支分别保持对应的
  concrete holder 实例、清理未选者；不克隆或重新形成 selected callback，不把异构 closure owner
  合流为 value。分支内依源码顺序处理三个实际 Map 查找、Boolean 结果及其只读输出，真实命中执行现有
  thunk（Borrow String → Unit），missing 返回 false 不调用；每个调用真实 receiver/key/action 读取及
  short loan 清理各一次，不提前结束 holder capture/根。使用现有 MapWithValue 与物理 concrete loan。
- 最终按实际 flat chosen Drop/ordinal 把物理 selected owner 退休一次并结束捕获 loan；两根继续保持，
  两真实 continuing predecessor 的同源非 callback 状态/已完成清理精确一致后进入公共尾部。
  两个 String root 按 Guide 的 ASAP 规则，保持现有实际 planner drop point/ordinal（不预设词法退出），不能把未选 holder 或 captured root 重复 Drop。
  任何未证实的 source/call/slot/loan/drop/cleanup 身份、额外 predecessor 或缺失 row 一律拒绝。
- 单次 source/typed/owned 证据索引，三处 exact call 有唯一记录；机械复制两个分支的有限序列 O(sites)，
  禁止每次重新扫描整个 unit、递归复制任意 CFG、合成虚假执行路径或放宽 verifier。
  SSA 源身份证明和 generic verifier 职责不互相替代；LLVM 仅复用现有 ABI。
- 不改变 CLI host intake，使用既有两真实入口，不能恢复 Compatibility 或 declare native success
  仅因 freeze 获得许可。未完成下一关要记录其真实首个拒绝并继续 fail-closed。

## 4. 验收及不覆盖面

- 正例原始 source 字节不改，两真实入口 check/build/run，精确退出 0、无 stderr、原始 stdout：
  `left\nfirst\nhit\nmiss\nleft\nthird\nlast\nleft\nright\nright\nfirst\nhit\nmiss\nright\nthird\nlast\nleft\nright\n`。
  真实选中闭包在两个 hit 的效果一致，miss 无 callback 效果，两个捕获根尾读均执行。
- FE 正例：仅该精确 subtype、源身份/polarity、三处真实 loans 及实际 normal ends、未选 holder
  BranchEntry 和最终 chosen drop、两根真实存活及后续原样 drop；前两次不 drop selected，缺失/重复任一
  证明必须拒绝。检查 wrong holder/root/source/call/arg、wrong predicate/branch、extra use/escape、
  missing/duplicate cleanup 等真实或受控负例。
- CG MemoryDocument/Rooted：普通 Refine 路由实际完成、三个真实 source-qualified 调用各对应两分支各自的三处真实物理 MapWithValue（共六处物理操作，只有三个 authored 源位置），
  三者同一个 concrete owner、不同且正确的 key/短 loan，真实结果条件 polarity、实际 branch-local
  Drop 与公共根尾部、SSA/LLVM 都通过；对错误来源、同类型替换、提前 drop/loan-end、重建 closure
  或错误缺失/命中路径负控 fail-closed。之后真实 native 结果才算验收。
- 保留原 `prebound_map_callback_choice_keeps_capture_live_across_a_miss`：分别提前消费 left/right，
  删除尾读以确定是后续 selected 调用维持 loan，双入口 L0135 且无 artifact。保留现有 L0137 capture
  逃逸、L0135 Map 访问冲突、inline hit/miss 与普通 preformed direct callback 正负控制。
- 不包含任意多次/异构 capture、可变或 exclusive callback、跨层/跨源 forwarding、return/storage、
  escaping/erased owning ABI、动态 instance、任意 CFG、循环或其他标准库回调拓宽。
  这些不是此次 Guide 语义的变更；若证明需要这种扩展，停止并单独评审。

已批准上述有界实施合同；不改变 Guide 或 ADR。当前只记录已实际观察的缺口和负控，所有生产实施及新验收仍待完成。

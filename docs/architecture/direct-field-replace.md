# Owned local 普通 class 一级字段 replace

> **性质**：当前实现事实 · **状态**：current · **读取时机**：修改直接字段 replace 的事实或后端边界时 · **唯一真源**：frontend / codegen 代码、测试与实际验收记录

## 当前集成状态

SPEC-0246 在原 main `8eb2cd3` 上已完成两入口 ownership、lowering、SSA/LLVM 与有界
frontend/native 验收，global/captured 和 paired target 身份已闭合，首轮双平台 PR CI 通过，
Spec 已归档。[PR #13](https://github.com/Halckon/Koven/pull/13) 最终 head
`c5507a51e0a630bb888a95b2f30247e09e1f60c5` 整合 PR #12 deinit 的 main `e6e1100` 后，
资源交叉与全部本地门禁、[双宿主 CI 36975900096](https://github.com/Halckon/koven/actions/runs/36975900096)
均通过，已合入 main `efc52b6993b60c0bdf5072ef1283c145479f7531`。
此前归档 head `4d84ed5b` 因冲突未产生 PR CI 是历史事件，不能以其 push 检查代替最终验证。
历史证据从[完成 Spec 索引](../archive/specs/README.md)追溯。
已交付的 whole-root replace / swap 仍见[root 专页](root-ownership-primitives.md)。

## 独立字段事实

单文件与 unit 发布 `FieldReplaceOwnershipPlan` / `UnitFieldReplaceOwnershipPlan`，通过
`field_replacements()` / `field_replacement(expression)` 查询。字段计划保留原 typed
intrinsic descriptor、精确 place、父 class 类型和新值 Copy / Move / Temporary 交付；unit
使用 source-qualified identity。它们不进入 root commit 查询，不以静态 descriptor 单独
授予正常继续的执行许可。unit 基础及 constant-enabled gate 有独立损坏事实拒绝测试。

unit 字段可变性在一次 ownership 分析内从全部 source 的声明收集，以完整 `UnitSymbolId`
索引，各 body checker 只读共享；使用文件不再决定字段是否为 var。跨文件 owned local
字段 replace 有 frontend 身份/拒绝回归和 CLI build/artifact/run 用例，同名旁源及相同局部
symbol ID 不覆盖权限。该修复不扩展直接字段 Borrow、普通字段赋值或 unit for lowering。

有界目标是 owned local 的普通非泛型 class 一级 `var` 字段；父绑定可为 `val` 或 `var`。
receiver / 字段投影的 Group 只透传 identity；字段与父绑定可变性分开检查。错误或 blocking
deferred 清空可执行计划，未正常继续的 operand 不发布 commit。producer 只接受 body-local
变量，并对 captured receiver 显式 deferred。unit 保存 call-qualified 的原始已批准 target
快照，防止发布后将 plan 与 loan 配对改到同类型 val 字段或另一 receiver；var/local/projection
合法性由封闭 producer 证明，gate 复核快照、typed descriptor/type、loan 与新值交付。

Unit 对普通非泛型 class 的显式 `inout this.field` 发布独立来源的字段计划。计划关联
原字段投影、当前接收者声明、以字段符号为根的已验证独占 loan 和新值交付。发布时按调用
冻结凭证，验证时拒绝另一方法的投影或声明。参数 receiver、裸字段名和共享捕获不获得该
能力。SSA 用 `ExclusiveHeapFieldLoan` 从当前 Inout receiver 建立子借用，
`HeapReceiverFieldExchange` 结束子借用并交付旧值。LLVM 复用原字段交换的 load/store。
替换值提前离开时只清理子借用，父 receiver 与旧字段保持活跃。不同字段可在独占子借用
期间建立共享投影或独占投影，整根访问及同字段冲突仍由 verifier 拒绝。

single/unit 的 drop planner 已修复 Member 作为 Place 时将父 owner 提前 ASAP 释放的问题：
投影不是 receiver 的完整 Value 交付，前缀期间仍保留父 owner。temporary 字段 receiver
在 Phase 2 按非 place 报 L0122，不推迟到 ownership 或后端伪装支持。

## SSA、lowering 与 LLVM

`HeapFieldExchange { owner, field: usize, loan, replacement }` 返回一个旧字段值，消耗
exclusive loan 与 MoveOnly replacement，保留父 owner 的完整身份。它与析构旧值的
`HeapFieldReplace` assignment 及 `RootReplace` / `RootSwap` 分开。

verifier 证明 loan 对应同一 owner 的精确 `HeapPayloadPlace → FieldPlace(field)`，CFG
每条 edge 成对核对 owner/loan，不只比较 alias root 集合。错误 owner/field、root/entry
Inout/reborrow loan、shared/inactive loan、消费/泄漏和结果 type/arity 有定向拒绝证据。
field exchange 过滤器已通过 13 项 SSA 测试和 1 项 LLVM 测试；后者内部覆盖 38 个 case。

两入口降低在新值求值前保存字段 loan，在正常 commit 时从当前 binding/pending 状态刷新
owner/loan，避免沿用 CFG 前身份。LLVM 先读旧字段，再存新字段；中间没有 drop、retain、
clone、分配或用户调用。旧字段成为独立 owner，父对象继续承载新字段；无新增 runtime ABI。

single 六项 native 与 unit 直接测试已运行 object/link/run，覆盖一次求值、父对象继续、
旧值借用/返回、Copyable 快照、return / break / continue、内层循环与 Abort 无 unwind，
并逐 pointer 核对新旧字段和父对象释放。unit 同时保留基础与 constant-enabled 入口的边界。

## 已验证表示与未扩大范围

直接测试覆盖整数、Boolean、String、普通 class、value class、Box、Rc 与顺序容器的若干
既有字段表示；unit 另覆盖 enum。single nullable class 正例通过显式 nullable local 初始化
字段后交换，不证明 constructor 中 `Node → Node?` 隐式包装已闭合。single Unit 字段构造
仍缺事实，unit `Rc<Int>?` 名义字段 layout 仍 Unsupported，不宣称任意源码 storage 已支持。

SPEC-0263 已修复 unit 跨文件 class `var` 字段可变性误报 L0134，声明与使用可位于不同
source，仍保持本页其它 receiver/表示限制。跨文件 `make()` 产生 replacement 是既有能力，
与本次跨文件字段声明查询分别验收。

nested fields、隐式字段、非当前 receiver 的参数路径、temporary receiver、index、
generic receiver、value-class receiver、closure/provenance、field swap 和普通 Inout ABI
不在本片。SSA AliasRoots 仍保留共同 root 约束父 owner 的移动与析构；直接字段 loan 的
不重叠判断见下文。字段 loan 活跃期间的 sibling Copyable read／clone 仍在 backend
明确 Unsupported，frontend 的合法性不因此改变。

SPEC-0264 接入 unit owned local 普通非泛型 class 的一级字段 Borrow 实参（如
`println(h.state)`），val/var 字段均可只读借用，调用结束后可继续 replace var 字段。投影与 loan 的
source/root/field/type 联合校验，复用 HeapPayloadPlace/FieldPlace 与 BorrowBegin/End，
不读取或复制字段 owner；父 owner 清理仍消费前端事实。普通与常量专用入口已有 native
读取、连续调用、精确指针释放和嵌套调用帧结束证据；常量入口另覆盖参数 return/break/continue。
SPEC-0368 补齐 unit 直接字段 sibling shared/exclusive 两个求值方向及嵌套 exchange。
独立字段来源证明只认唯一 owner root、相同父类型和不同一级字段；CFG 合流保留每条入边，
未知来源、混合字段／root 与无来源循环不能建立证明。嵌套投影不建立自己的路径，只沿用外层
一级字段的路径（SPEC-1520），因此能与外层的兄弟字段区分，不能与该字段内的任何位置区分；
容器元素与借用结果同样沿用容器或来源所在的字段，元素之间仍只凭常量下标区分；元素内部的位置沿用最外层元素的下标（[SPEC-1563](../archive/specs/1563-v1-place-and-temporary-operands.md)），更内层容器自己的下标不参与比较。`borrow val` 从具名普通 class 局部的字段借用时也走 HeapPayloadPlace/FieldPlace，
因此借用期间兄弟字段仍可写入（[SPEC-1523](../archive/specs/1523-v1-accepted-source-lowering.md)）。BorrowBegin 和
HeapFieldExchange 使用该证明排除兄弟字段冲突；全局 overlap、父 owner move/drop 和
root exchange 继续使用完整 root。文本 receiver 与参数中的 sibling replace 已有 native
输出、逐指针释放及分支提前 return 清理测试；不扩展上文 Copyable read／clone 的边界。
普通 field 值直接置于复杂 `&&`
的既有 MissingFact 未扩大；快照在条件前读取到 local 再比较，不声称新增短路支持。

PR #12 的[普通资源 deinit](resource-deinit.md)现已进入 main，当前整合包含该实现。
资源字段交叉已通过 4 项前端与 8 项 single/unit native：父对象和旧值各自保留词法义务，
commit 不提前执行 deinit，正常与控制退出按实际 owner 唯一清理，Abort 不 unwind；8/6/5
组分配/释放逐 pointer 核对。合并后 core、63-target stage 与 Guide 已重跑通过。
本片原有界范围保持，沿用现有 payload ABI，不新增跨线程原子语义或语言规则。

## 测试位置

- frontend：`ownership_field_replace`，unit `field_replace_` validation；已纳入 stage 脚本
- single lowering/native：`field_replace_lower_tests.rs`、`native_field_replace_tests.rs`
- unit lowering/native：`unit_field_replace_tests.rs`
- 资源交叉：`ownership_resource_deinit` 的 `direct_field_resource`；两份 `field_resource_replace_tests.rs`
- verifier：`verify_ownership/field_exchange_tests.rs`
- LLVM：`llvm/adapter/root_exchange_tests.rs` 内 field exchange 测试

实际批次数不累加为一次执行；13 项字段 integration 与 3 项内部 gate 覆盖最终身份边界。
首轮两宿主均执行 core、61-target stage 与 201 项 Guide；macOS 仅保留既有 LLDB 权限 ignore。
新 main 整合重跑的 stage 为 63 targets / 810，Guide 201；上述最终 head 的双宿主结果已实际通过；有界证据不代表 frontend 全量通过。

SPEC-0279 的实际完整CI推动修正了旧Borrow参数字段拒绝断言：普通非泛型class
Borrow参数的一级String字段现在通过SharedHeapFieldLoan只读交付；两视图均核child结束、
parent保留且无whole-owner Read，并以普通LLVM链接执行输出核验。nested/generic/owned-local value-class、
own参数四项负控保留；原pending replacement的两项sibling负例现改为上述native正例，
不据此开放通用借用返回或全部字段形态。

## 普通 Borrow inline 参数字段

普通 Borrow 非泛型 value-class 参数的直接字段现在由真实 entry shared loan 派生
`SharedFieldLoan`：Copyable Read 后结束 child，同步字段 Borrow 在 call 后结束，entry parent
不显式结束；不物化整个 MoveOnly owner。一级 Copyable 字段复制后可继续用既有 owned
AggregateProject，不产生多级 loan。新路径拒绝 capture/结果绑定根，以及字段 child 成为
Borrow/Carrier 结果来源的情况；非来源参数仍同步结束，来源判断保留 named/Group/receiver
真实身份。owned inline direct-field、generic 与 MoveOnly 多级投影边界不扩。
[0309 合同](../archive/specs/0309-borrow-value-class-fields.md)记录两入口普通源码回归与交付状态。

Resource terminal 的 field 返回与中断测试使用 MemoryDocument/Rooted Unit 完整 drop 表、
原 AST 边界与固定顺序期望；parent owner identity、old/new owner 不同的独立 Single
witness 仍保留。此为测试观察入口收敛，不扩张 owner transport graph 的 field/terminal 能力。

## 自有堆字段交换

直接堆字段可与另一直接字段、可变局部根或可变顺序容器元素交换。
`ProjectedSwap` 消费两个精确的独占借用，加载两个旧值后完成写回。
父对象继续持有字段。局部根接收新的 SSA 值。字段借用保持活跃时，
后续实参可通过确切的兄弟字段借用读取或赋值。父对象经过 CFG 合流时，
SSA 可沿每条入边都传递同一值的链保留归一后的字段身份。前缀提前
结束时，已建立的借用沿原退出清理顺序处理。[SPEC-0392 §367](../archive/specs/0392-compiler-layered-review.md#367-r4-自有堆字段的原子-swap)

具名 Inout 类形参和当前 Inout 方法接收者使用同一字段重借用指令。
交换完成后父借用继续有效。沿 CFG 转发的父借用结束时，路径检查
会同步退休同一权限的其他表示。接收者专用字段置换保留当前
接收者约束。[SPEC-0392 §368](../archive/specs/0392-compiler-layered-review.md#368-r4-经-inout-类形参和接收者交换堆字段)

Unit 具名 Inout 类形参的直接字段 replace 使用同一字段重借用，
由 `InoutExchange` 结束子借用并交付旧字段值。父参数槽保持可用，
RHS 提前退出时跳过提交。[SPEC-0392 §369](../archive/specs/0392-compiler-layered-review.md#369-r4-直接-inout-根与具名参数字段置换)

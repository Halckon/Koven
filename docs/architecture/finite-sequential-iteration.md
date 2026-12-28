# 顺序迭代事实与provider

> **性质**：当前实现事实 · **状态**：current · **读取时机**：修改迭代事实校验、资源元素或provider provenance时 · **唯一真源**：frontend/codegen实现与测试

## Frontend事实与消费次序

出口phi仅在binding仍存活时保留非ASAP resource义务；不因缺少后继读取丢弃它，也不复活已消费binding。
`IterationExitPlan::condition`只读发布规划时的实际path，发布阶段不重读后续状态。
`validate_iteration_facts`以同轮typed descriptor核对source求值、Shared bindings、退出condition与
element/provider/source清理顺序；temporary-root替换和漏Return descriptor被拒绝。
codegen按identity→diagnostics→deferred→constants→for schema消费；字段封闭，无public mutation入口。
Return descriptor只要求最近callable内的循环退出；读取现有名称作用域排除嵌套lambda/函数Return，
循环自身位于lambda内时仍必须保留真实Return退出，不建立跨callable返回语义。

Single 的待定来源保留恢复类型，待定性随局部绑定、解构和迭代绑定传递。
待定循环只做求值与循环体的所有权恢复，不发布 provider 计划或清理动作，最终准入仍保留来源诊断。
Single 的普通局部 `var` 按可达赋值与分支出口更新待定性。短路真假边保留各自绑定，
普通调用按源码实参顺序传播正常出口。发现待定回边的循环用既有事务快照重算。
普通运算、字符串插值、容器构造、专用调用以及下标读写共用操作数的恢复检查。
跨调用写回和其他复合表达式仍有独立边界。

## SSA与资源边界

本机恢复增加direct nongeneric resource class容器元素与resource value-class字段支持。
借用Cell字段保留root loan，Copyable字段读取副本，MoveOnly字段作为Borrow交付；
constant-present drop只接受exact source或resource binding的有限Header/Exit入边图，
全部实际运输边必须保留同一symbol，并归于唯一Always Entry来源；独立control条件仍需DAG蕴含。
动态来源和普通非source owner不由此放行，不新建存在位ABI。

provider lifetime另用独立path-correlated provenance状态，沿实际edge并行重绑定loan/place，
保留结束来源的tombstone，拒绝stale place和reborrow revival；固定预算耗尽明确拒绝。
原SharedFieldLoan全局alias配对的误报边界保持，不宣称通用verifier重写。
test-only SyntheticZero仅供内部SSA的MoveOnly ZST计数夹具；实际container drop loop保持，
插桩区分logical element/container drop与storage malloc/free，不提供源码ZST能力。
本次本机通过范围见[恢复账本](../archive/development/recovery-local-delivery.md)。

## 实现入口

- frontend：`ownership_checking/iteration_validation.rs`、`drop_planner/iteration/phi_state.rs`。
- lowering：`lower_frontend/constant_presence.rs`、`aggregate.rs`、`borrow_argument.rs`。
- verifier：`verify_ownership/provider_lifetime.rs`，沿真实CFG独立检查有限状态。
- 实际native与ZST测试：`native_sequential_for_tests/owned_source_tests.rs`、`llvm/synthetic_zst_tests.rs`。

unit 普通与 constant-enabled driver 已消费同轮 source-qualified iteration 事实：
Array/List/MutableList 的 named owned、Borrow 参数与 temporary source 均可真实 object/link/run。
长度在 preheader 求一次快照，source 仅求值一次；source/length/cursor/element 经已有 pending
运输跨 CFG，复用 single provider 的 snapshot、guard、element 与固定步长 primitive，无 provider 分配。

临时顺序源与局部 `val` 解构在同一 callable 组合时，Refine 完成整个 body 预检后再判断路由。
已验证的局部解构可满足临时源的额外路由条件，也可与同一 callable 的 `while` 和已验证的
named 或 temporary 顺序迭代组合。准入仍要求在该 callable 的可达 body 内验证解构，
与语句先后无关。前端已知不可达的解构仍发布类型事实，但不能作为组合的准入依据。
组合中的 `while` 和顺序 `for` 在头部前结束被重赋值根的外层可空证明，保留其他根的证明。
同一 callable 的局部解构与 `while` 也可单独组合。仅当该循环通过预检且实际使外层证明
失效时，才以此作为重试的准入依据。
其他 provider 与无本地解构的顺序迭代沿用原路由条件。
顺序迭代的 while 门禁按名称解析的最近 callable 归属判断。内层 lambda 的 while 只影响
自身。索引按 SourceUnit 懒建一次，函数实例、thunk 和准入重试共用。

名称、discard 与 nongeneric value-class 借用解构支持 fallthrough、continue、break、return 及
嵌套 for/while；cleanup 按前端完整动作序列执行一次，call/receiver loan 以 fact 身份映射实际
pending 槽，conditional receiver 按具体 Copyable/MoveOnly 类型执行。return 的 owner/copy 先交付，
再清理局部 owner、element、source 与临时源；Abort 不展开，source 中转移不清理尚未 Acquire 的 provider。

single 的非 Resource owned Array/List/MutableList source 已有单 owner/单 loop 条件 continue
证明：唯一声明 initializer（仅透明 Group）或 own 参数 Always Entry 建立 Header；在精确
Header selector=present 的局部 cofactor 下逐条证明 Continue/Fallthrough，再独立证明 live
Exit；dead source 允许 absent Exit，在 EndSource 后消费 Header。原 Resource/global
implies 不变，不新建运行时条件。replacement/alias、跨 loop phi seed、field/Inout/RangeView
不由新 helper 放行；外层每轮 fresh seed 的独立 inner 实例有普通源码结构/native 对照。
真实 owner、source loan、单次 snapshot 和 cursor 沿实际 edge 核验，Map 组合见
[loop owner](map-loop-owner-carry.md#owned-source-的独立证明)，本次验收见
[SPEC-0312](../archive/specs/0312-owned-source-conditional-continue.md)。unit 两视图独立四格原已通过，
这里的生产修复仅作用于 single；temporary/Borrow 路径保持原实现。

普通 continue 的四份原嵌套/顺序循环源码另有 strict MemoryDocument Unit 对照：fresh inner、
独立 inner、同源 nested 与同源 sequential 均取得原 main 的 verified SSA/LLVM；每份保留两个
真实 source-qualified iteration plan 与 element access。Legacy 仍只接受 fresh inner，其他
三份在原 keys 声明处 UnsupportedNode；完整 kind/source/23..27 范围固定且旧见证保留。
这是既有能力差分的 test-only 合同，净退休0，不据此证明任意循环 owner/phi、native 释放或
两个入口的完整行为等价。

single owned source的单条件Return现由[0314](../archive/specs/0314-owned-source-conditional-return.md)
独立证明：3 exits/3 incoming，Return不入phi；真实Entry和唯一Fallthrough先建立Header，
再分别核Return path∧Header presence精确Drop、正常live Exit运输或dead absent Exit。
Continue helper的专属gate、全局implies、Resource与frontend/model/verifier/LLVM保持原义。
三个容器×local/own×live/dead、无Map/Map的24single格经精确SSA与原版native验收；
unit basic/constant24格原SSA能力及独立native单列，未改unit生产。
两body Resource/borrowed String operand、独立owned结果、同型decoy、fresh inner真实实例、
耗尽后权限恢复有有界证据；多return、替换/alias、跨loop及Resource新条件能力不由此扩大。

普通 return 的八份原边界输入另有 strict basic Unit 对照：双 return、mixed continue、
replacement/alias、Resource source及三种跨循环组合，均保留同轮真实 For/provider 身份、
原 main entry和对应 element access，并通过SSA/LLVM。Legacy八项拒绝仍精确定位原 keys
声明，完整 kind/source/span固定，旧见证净退休0。此 test-only能力差分不扩大生产准入，
也不证明两个入口完整等价、任意动态owner/phi或native资源释放。

活动标准 Result.Ok 的直接 Array、List 和 MutableList 成功字段，复用活动载荷的共享 loan 和顺序 provider。
上述原始范围见 [SPEC-0838](../archive/specs/0838-result-success-sequential-iteration.md)。
[SPEC-1424](../archive/specs/1424-v1-survey-repairs.md) 另支持具名所有者的直接容器字段。
typed 投影、根与字段路径必须匹配。局部所有者的父借用晚于来源结束。
提前返回和错误传播沿每条退出路径结束元素和来源，再按词法顺序结束关联绑定与所有者。
临时枚举数组的正常遍历和临时字符串数组的字面量返回须验证相应出口。
隐式成员、this 字段和 Inout 整表迭代仍在拒绝对照中。
具名借用元素的直接 String 字段，可凭精确调用 loan 事实进入同步共享实参。
[SPEC-0840](../archive/specs/0840-sequential-element-string-field-borrow.md) 覆盖非泛型 MoveOnly 值类。
自然循环内 captured Borrow closure 的0/1/3元素在普通/常量两视图已通过正常object/link/run；
显式 EndCaptureLoan 退出不因此取得一般支持，不以stdout证明分配/析构数量。
其余两视图边界负例核 LLVM 调用为零并逐字节保全旧产物；ordinary/constant
混轮 facts 仍在 lowering 前拒绝。实际 for 的 allocator oracle 逐 pointer 核 class 元素、临时源、
局部/外围 owner 与 conditional receiver 的唯一释放顺序，Report 直接读取教程原源码另核 String drop。
测试入口为 `native/unit_for_*tests.rs`；single provider/native 回归单独保留。

普通 continue 的透明分组、跨函数同名 keys 和 alias 三份原源码另保留 strict Unit 对照。
同轮 source-qualified root 精确指向各自 keys 声明；跨函数两 provider 分别为 Array/List，
实际 main→first 调用定位原 first()，callee 与原声明身份一致，SSA/LLVM均验证。
Legacy 两成功路径及 alias 在 keys 53..57 的完整 UnsupportedNode 拒绝原样保留，净退休0。
这些 test-only 身份合同不代表一般 alias/owner phi 闭合、完整跨入口等价或 native 释放证明。

## Compilation-unit 前端事实

`UnitSequentialIterationDescriptor` 与 `UnitIterationOwnershipPlan` 通过 source-qualified statement
交接；Array/List/MutableList 的 owned、Borrow、Inout、field、temporary source 均建立 Shared
source/element loan。具名与解构 binding 只借用元素；临时源及临时字段接收者保活到 EndSource。
`source_access` 描述能力而非源形状：`this.field` 的 place root 是 Field symbol 且 projection
列表可为空，消费者必须读取已验证的 symbol/projection 身份，不能把它误认作 named Borrow 参数。
原生阶段由 `refine/build/container_for/source_loan.rs` 统一建立来源借用：Inout 作共享再借用，
字段链与下标链逐层借用，父借用按 `EndSource` 逆序归还（SPEC-1520）。

`iteration_cleanup_at(point)` 发布同点完整清理序列，嵌套 return 各 plan 引用等值动作，消费者
执行一次且不再重复执行平面 drops。实际已求值 call 前缀先 EndCallLoan，局部 closure 先结束
Shared capture，然后清理 element、provider/source 与临时 owner；最近 loop/callable 限定退出。
Abort 和 source 自身在 Acquire 前的转移不发布该 provider 的清理。常量入口仅为实际可达
provider 发布计划，与普通 capability 隔离；两出口均验证模板身份、完整退出及有序动作。

`ownership_iteration::control_exits_unit` 以相同源码分别消费 MemoryDocument 与 Rooted Unit，
保留临时源 break/continue/return、嵌套跳转、内层 while break 和三类有序退出的原合同。
嵌套 return 另核 AST Return 身份、两 provider 的完整同点动作及 `iteration_cleanup_at`；
named source break 与该 named local/outer 用例仍保留 Single owner identity 见证。
这六项前端合同不替代动态循环 owner/phi、条件清理或 native 释放证明。

普通 owned-source continue 的五个非法源码另在 codegen 消费者核对完整 Legacy 与 strict
MemoryDocument Unit 诊断：source move、索引写入、MutableList add/removeLast 及元素移出。
两路保留同一错误码、primary 和原冲突标签；Unit 的 L0135 文案区分 move/mutation/new loan，
move 与元素移出另带选中参数标签。差异分别固定为完整 oracle，旧 Legacy 见证未退休；
这些 Phase 3 拒绝合同不产生 SSA/native capability，也不证明动态 owner 或借用全序闭合。

实现入口为 frontend `compilation_unit/iteration.rs`、`dataflow/iteration.rs`、
`dataflow/drop_planner/iteration.rs` 与 `iteration_validation.rs`。unit native 消费入口为
`ssa/unit_lower/loop_control/iteration.rs` 与 `iteration_cleanup.rs`；保留上节列明的表示边界。

conditional `StaticSelf` receiver 的析构也以 `DropConditionalReceiver` 进入同点完整序列；
下游仅在具体MoveOnly实例执行，Copyable跳过，不重复消费同点平面conditional facts。
原 `preceding_drops` 保留非迭代消费兼容；它只计普通drop，不能定位provider动作之间的位置。
验证器另核pending receiver形成时的provider集合，确保body内receiver在EndElement之前、
外围receiver在EndSource之后；嵌套return按每个frame的loop depth清理pending owner。

## 数值 Range owned 快照

SPEC-0329 的 single/unit 类型计划已按环境绑定的 IntRange/LongRange 身份发布 NumericRange，
endpoint 为 Int/Long，delivery 为 Value。ownership 对 source 执行普通 Read，使用
OwnedSnapshot(expression) 与 BorrowedSource(target) 区分；不为数值 source/element 创建 loan。
具名元素是 Owned Copyable，discard 不建立 binding；各退出保留词法清理边界而没有 EndSource。
旧借用 provider 的来源能力、temporary 延寿及 source loan 保持原路径。

数值快照正例由 Rooted/MemoryDocument Unit 保原计划、复制/返回元素、重赋原 source 和退出合同；外层容器 loan 负例仍保 Single/Unit 完整不同诊断，旧 helper 的条件 validator 路径保留。
两 lower 使用独立 Value 状态：source 一次投影 first/last/empty，空值直接退出；
normal/continue 清理后先判 current==last，仅非终值边进入增量块，不计算 length。
break/return 沿真实退出计划保留外层 loan；当前 Linux single/project 有界 native 已核
快照隔离、Int/Long 极值及 38 次资源析构顺序，双平台与私有负控已按 PR115 实现 CI 有界验收。
provider 验证器只投影入口不可用历史，保留完整 lineage 与 inactive；预算及耗尽拒绝不变。
验收与旧 p34 门槛演进责任见 [SPEC-0329](../archive/specs/0329-integer-range-iteration.md)。

## V1 用户程序的借用和交付

[SPEC-1424](../archive/specs/1424-v1-survey-repairs.md) 的元素 String 字段读取以整个元素为共享借用目标，
typed 字段投影选择具体成员。二元运算在两个操作数都完成后释放借用。Map 下标查询和成员检测复用源码顺序，
求第二项期间不得移动或修改第一项的来源。Map 字段写入及转发核对独占字段来源与活动后代。

顺序容器的可变字段或 Inout 元素替换先固定下标并交付右值，随后才取独占元素槽。
MoveOnly 元素使用 InoutExchange 写入并交回旧值，单独 Drop，保持 Guide 12 的提交顺序。
普通 Inout 整值仍按原规则处理。循环回边只在逐边核对容器所有者与共享借用独立后消除保守重叠。

稳定局部量在发散守卫后唯一剩余的枚举分支仅用于补全明确的载荷字段读取，后续整体读取保留根类型。
嵌套数组初始化器可在无捕获时使用自身参数。同步原地回调的私有入口可交付自有 String，
保留标量捕获和无转发限制。线程程序动态 String 的 println 可将正文和 LF 一次交给 writev，
短写仍失败，未增加并发输出排序或任意长度整行原子性保证。

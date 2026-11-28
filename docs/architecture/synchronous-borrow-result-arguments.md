# 普通借用结果的同步 Borrow 实参

> **性质**：当前实现事实 · **状态**：current · **读取时机**：修改普通借用结果的同步调用消费时 · **唯一真源**：frontend/codegen源码及正常source测试

具名普通函数可在直线caller中通过 `observe(view(source))` 消费已支持的普通借用结果。
outer返回Unit或既有owned结果；inner沿多参数Borrow/Value、具名wrapper、具体泛型、字段
返回及透明Group合同。语言依据为[Guide10](../guide/10-ownership-borrowing-drop.md#普通借用结果与显式局部绑定)，
参数/结果ABI继续由ADR-0016/0029规定。

## 前端来源与终止事实

`BorrowResultFacts::call_uses()`发布`BorrowCallUseFact`：规范inner调用、outer调用、原始
argument identity、原`BorrowSourceLoan`、canonical来源lease、既有parent与outer CallReturn。
Group只归一inner调用，原outer operand仍保留；没有伪造binding symbol或payload owner。

两入口按源码顺序检查参数；inner来源Shared active loan在成功返回后转由outer call持有，
再发布outer operand的canonical LoanFact。该lease用于重叠权限；lowering必须用返回的真实
payload Loan，不把source对象地址当payload。后续operand的own move或exclusive重叠仍冲突。
错误来源/owned交付、诊断或deferred沿现有原子发布门清空call-use事实。
失败assignment另按进入RHS前保存的call-use长度撤回新增消费，与source loan回滚同步，
保留已完成前缀；成功赋值不截断。此局部事务修复不改变原全局失败门或语言准入。

single把原source loan从inner PendingCall移入outer帧，保持原call/argument identity，
在outer返回发布显式LoanEndFact；同帧普通operand/result先于continued祖先发布。
其`loans_ending_at`仍限定原call，codegen另核source的精确终止事实。unit保留自身按call枚举
的loan查询，在inner清理前将canonical owner交给outer pending borrow，防止ASAP提前drop。
两入口不把结果当MoveOnly temporary，也不改变Resource词法析构策略。

## 准入扫描复用

Unit checker 私有 `OnceCell` 缓存当前 parsed/typed 输入的稀疏 span 候选：普通函数、
原函数级与调用级禁用节点，以及精确 typed Nothing 节点。仍使用原包含关系及最短函数
选择规则，Nothing 保留原 offset-only 判断；不推断 CFG、不扩大准入或发布权限。
缓存不含可回滚事实，生命周期限定于同一 checker。一次建立遍历 AST，另含逐表达式
类型查询；每次查询仅扫描候选，多个函数或大量禁用节点仍可能有二次最坏成本。

Range 清理规划在 checker 完成事务回滚后，按完整 `UnitExpressionId` 对已生成的
`RangeUseFact` 建一次只读索引。规划器的临时值归属、同步消费者和迭代 provider 查询复用
同一原始事实；保留首条匹配与发布顺序。每次查询不再扫全表，也不扩大 Range 准入。 普通借用与 Range 返回来源则在规划前按完整 `UnitExpressionId` 合并成只读集合，只决定返还原表达式是否按读取规划，不改变来源、容许范围或清理。实际 8/16 组源码将 152/304 次表达式查询的逐行访问从 2312/9232 次替换为 152/304 次索引查询（不含一次性索引构建；不是耗时测量）。

普通 Refine 准入与生成共享同一份只读同步借用见证索引：用完整 `(outer call, argument)`
查找第一条已发布的事实。仍由消费者分别核对内层调用、真实来源与退出点。这只消除重复
的全表查询；Carrier 不能借用这份索引代替自身的接管证明。

## SSA 与普通 native

single普通DirectCall在局部Vec中运输`lower_result_call`返回的新建source祖先；outer先结束
参数/result loan，再结束这些祖先，最后消费owner drop。unit复用既有argument_loans/
created_loans调用帧，按每条依赖链子先父的偏序清理。独立链可交错收尾；相关owner必须等
全部关联loan结束才drop。已存在的Borrow entry或borrow val parent不在本次created链中。

`BorrowCall`结果直接作为`DirectCall`的Loan operand，不创建owned payload或隐式copy/retain。
既有verifier验证活性、target、唯一来源及依赖；LLVM继续交付原target-storage pointer，
本片未增加公共SSA operation、verifier豁免或LLVM ABI。

源码测试覆盖single与真正跨文件unit，包括named反排的同类型Resource实参值/析构顺序、
source与payload类型不同的实际字段loan、两层wrapper、同root多结果、ASAP最后使用、Resource
词法析构、Borrow entry与已存在借用作来源/辅助参数；同root在不同outer生命周期中复用时，
较早consumer清理不结束较晚consumer的loan或owner。验证读取正常source产生的原样Program，
随后使用原版LLVM/object/link/run；实际命令和运行范围见[SPEC-0307](../archive/specs/0307-synchronous-borrow-result-arguments.md)。

## 本地候选：后序实参裸 return

普通 Unit 的一个受限调用形态允许在后序实参求值中提前离开：具名、非泛型的顶层 Unit
函数含局部 `List<Int>`、`observe(id(xs), if (stop) { return } else 1)`（或等范围的
`if (stop) 1 else { return }`）以及后续 `consume(xs)`。`id` 的借用结果来自该局部 owner，外层选择普通 Borrow 参数；继续边为
整数常量；对固定局部 List 和裸 Unit 提前返回，也可直接读同一 caller 的第二个默认 Borrow Int 形参。这里不是通用 CFG 准入。本地 `83d3aac0` 把普通借用结果的两处后端语法扫描改为按源惰性索引，查找仍按原最内层函数和语法节点诊断顺序；0/8/16 个真实可达调用验证零候选不建索引、相关局部访问翻倍（非计时）。前端 source-qualified 调用索引按文件惰性创建一次，
命中后仍核查具体 AST、绑定和类型，不能把另一调用的形态作为本次证明。
退出证明按 consumer 实参与 return 位置收集已发生的动作，每个源仅遍历一次真实清理序列，
保留动作原序及重证拒绝。
局部 `val xs` 也可由已解析、带函数体、非泛型的顶层无参普通调用交付 owned
`List<Int>`；前置调用须有正常续点，不凭源码函数名推断，仍由原 planner 的实际形成
局部 owner 和同一借用链验证两个出口。无参 factory 的窄形也支持拥有实际 String 元素的 `List<String>`，验证两个出口均先释放元素再释放列表。不开放带实参调用、借用结果或任意初始化表达式。
同一受限组合也接受由 `run(stop: Boolean, own xs: List<Int>)` 接收的原始 List owner，
两形参的声明顺序不限，仍按实际绑定识别 owner 与条件；
此时 caller 函数体只有上述同步调用和随后移交 `xs`；planner 必须在实际入口参数绑定中
找到仍未被替换的 owner，不能把其他 caller root 或临时值当作来源。

普通 Unit 的 typed call 查询在类型 trial 完成后按完整 `UnitExpressionId` 建一次位置索引。保留原描述符顺序、来源身份与恢复模式中禁止发布执行事实的边界。普通借用来源和 Range
的合法产物查询复用该索引，避免为每次查找扫描整个 Unit 的 call 表。索引不授予新的准入。

真实 planner 必须同时发布同一 child、source 和 owner 的退出证明；提前边按顺序结束 child、结束 source、释放 owner，不调 consumer。正常边仍调用 consumer，结束同一借用链，
随后移交原 owner。细化层只消费这份已封存证明，不添加新 SSA 操作或更改 LLVM ABI。
独立的 Copyable 返回片仅覆盖显式内建 `Int` 结果、同一局部字面量 List 构造、提前和
正常两条路径均直接返回无后缀 Int 字面量的四语句 caller。提前边先生成该实际 SSA 结果，
再结束 child/source loan 并释放 owner、最后返回该结果；正常边仍调用 consumer、移交
原 owner，再返回自己的结果。该片不开放计算/有副作用的返回表达式或其他 owner 来源。

## 保持的边界

本地 `46e8ea96` 已在普通 Unit 支持一个精确的同源表达式体：
`fun wrap(source: String): borrow String from source = view(view(source))`。两个具名非泛型
调用都必须从实际唯一 Shared String 参数返回。Planner 从内层调用完成处保留原来源借用，
在同一真实返回点连同外层子借用一起移交；缺失任一实际凭据则不发布。两布局的 SSA 和
LLVM 核对外层确实接收内层返回的 loan，最终返回外层 loan，途中不结束借用或创建新的
存储；Mac 原生在调用方先读后移交同一 String，唯一分配仅释放一次。

普通 Unit 另接通一个精确的[嵌套局部绑定](../../crates/lang-codegen/src/ssa/mixed_borrow_boundary_tests/ordinary_nested_local.rs)：
不可变局部 String 由内建字面量 `clone()` 创建，词法块中用 `borrow val item = view(view(source))`
建立共享借用并读取；退出后移交同一个来源。前端只接受同次分析中的实际双层调用、词法
结束及原 owner 移交；现有 Refine 依次结束外层、内层和本次创建的根借用，不在调用方析构
原 String。两布局普通 SSA 和 LLVM 均验证；Mac Rooted 原生输出 `kept`，唯一堆分配仅释放一次。
提前移交的近例仍拒绝，独立源码错误不发布所有权产物。

同一普通路径另可由真实无参、非泛型直接工厂创建这个局部 owner。只承认经类型检查选中
的拥有式 String 返回，其实际表达式体是内建字面量 `clone()`。两布局的真实 DirectCall
结果与后续 RootPlace 和拥有式移交是同一个值；调用方不额外 clone 或析构。两布局通过
普通 SSA/LLVM，Mac Rooted 原生输出 `kept`，一次堆分配对应一次释放。其他工厂、提前
移交及独立源码错误仍拒绝。

普通 Unit 另支持[真实 List 迭代中的每轮新借用](../../crates/lang-codegen/src/ssa/mixed_borrow_boundary_tests/ordinary_fresh_list.rs)：
标准借用 `List<Int>` 的 `for` 体从独立的局部拥有式 String 建立并读取一次共享结果。
本轮结束结果、来源和实际元素借用后才回边；回边保留当前 List provider，实际耗尽才结束
它，不结束传入的 List 借用。零轮不建立循环体借用，退出仍只移交原 String。
两布局通过普通 SSA/LLVM；Mac Rooted 原生验证零轮、两轮、两次 `kept` 和三次实际分配
的释放顺序。此例不开放 `break`、`continue`、`return` 或其他循环形态，独立源码错误
仍禁止发布凭据。

其他嵌套局部形态、块式或更深返回未由此放开；错来源仍报 L0162，块式近例仍报 L0164。temporary 来源、其余 actual receiver/Inout 来源、间接/内建特殊调用、跨线程、
上述形态以外的 CFG/loop 与含 Nothing 的 outer 调用前缀仍无本片延续证明。

本地 `d15a2664` 在默认普通路径新增独立的双根限形：两个不同局部 `List<Int>` 经各自借用返回进入同一次同步顶层调用，第三个具名 Boolean 控制的显式 `own Int` 实参可裸早退。两个来源、退出点与动作顺序必须联合验证；早退无调用，先结束两条借用链，再按逆声明顺序释放原列表。正常分支传给实际消费者，结束借用后移交原列表。两布局的 SSA/LLVM 和 macOS 原生均验证，拒绝同根、改变尾部移交顺序与计算式。本地 `870a9fe4` 另接纳左 List 为实际 `own` 入口形参、右 List 仍为局部的窄形态；两布局 SSA/LLVM 查核借用根来自实际入口 Value，早退先析构局部值，再析构该入口值。本地 `62a33e49` 另允许右 List 为入口拥有形参、左 List 局部；两布局 SSA/LLVM 区分逆实参顺序结束借用（右、左），与逆声明顺序释放所有者（左局部、右入口）。相近形态的共享形参、同根和改变尾部移交顺序仍拒绝；右入口形参另有 macOS 原生对照（`39638c74`）：调用方先构造右侧原列表，实际仍先释放左侧局部，再释放右侧入口，四次物理分配各释放一次；左入口变体未另跑原生。本地 `626bc433` 还验证了两个独立 `own List<Int>` 都是实际入口 Value（函数体不分配新列表）：两种参数声明顺序、两布局的 SSA/LLVM 均按实参逆序结束借用、按实际参数声明逆序释放原值；同根与共享形参仍拒绝。此变体未另跑原生。本地 `f42673bd` 另接纳两个真实无参工厂调用各返回 owned `List<String>` 的同形调用；`3c0e7082` 也验证同一工厂的两个独立调用点，各有独立的实际拥有结果（不开放同根、内联构造、任意泛型或带参工厂）；两布局 SSA/LLVM 和 macOS 原生验证早退时先销毁各 List 内实际拥有的字符串，再按原所有者顺序释放两份 List，正常路径读取并移交两份原值。

本地 `bd2f8e34` 已在普通路径支持更窄的无提前退出形态 `reader.observe(id(xs))`：调用方的唯一借用形参为导入的普通非 Resource 名义类型，原 List 与接收者根不同，方法只有一个同步 Borrow 实参，调用后按既有合同移交原 List。实际调用返回后按序结束 List 子借用、List 来源借用、Reader 子借用，再移交 List；Reader 外部入口借用不结束。定向 SSA/LLVM 与 macOS 原生验证通过，两个物理分配各释放一次，增加第二实参仍报 L0164。
本地 `310b1e32` 进一步在默认入口支持 `reader.observe(id(xs), if (stop) { return } else 1)`，仅限同一局部 List 正常后移交、导入的普通 Borrow 接收者、第二形参显式 `own Int`、直接具名条件和裸 return。三条真实借用在提前边结束后才释放 List，正常边调用后结束再移交；继承的 Reader 借用两边均不断。两布局 SSA/LLVM、Mac 原生通过，额外参数、Resource Reader、外来 List 来源仍 L0164。本地 `c329b68d` 在同一窄形态补共享 `Int`：实际标量临时借用只在继续边建立，调用后先结束，再结束两层 List 和 Reader 子借用；提前边仍仅三条，无标量借用。定向 SSA/LLVM、Mac 原生通过，计算式 else 仍 L0164。更早基线中，此组合在两种 Unit 布局完成类型检查（借用接收者为 Place），但普通所有权入口在 `id(xs)` 报 L0164，不发布交接、退出清理或接收者前缀事实；未进入 SSA。隔离的精确前端试验以实际待处理的不同根 Shared 借用校验交接，两布局在同一 ControlTransfer 依序结束 child、List 来源、本次 Reader 重借，再释放原列表；不释放外来 Reader，正常边单独发布真实完成见证。默认诊断保持。临时的既有非默认测试支持将同一真实前端产物交给未经修改的普通 Unit 后端后，两布局均通过 SSA 验证与 LLVM 生成；随后另一隔离 SSA 探针使用已核验的接收者事实，从实际 Reader 入口借用构造唯一独立 SharedReborrow。两布局沿真实 stop 条件验证：早退不派发，依次结束两层 List 借用和 Reader 子借用，再唯一释放原列表；正常派发同一子借用并将同一列表移交给 consume；两边不结束 Reader 入口借用。SSA/LLVM 与 macOS native 通过：两次调用的 List 各先唯一释放，外来 Reader 两次调用后仍可读、最后在调用方唯一释放；实际分配身份顺序 [1,2,0]。默认边界未改。非 Range 的同源 `Int?` 分支（非空经 `view((source))` 转发、其余直接返回 `source`）已在两种 Unit 布局通过前端并发布真实转发与同步消费事实；普通入口在 `wrap` 的借用返回声明仍报 UnsupportedNode，未达 SSA/LLVM。改为从另一参数返回的一臂仍报 L0162。隔离的显式启用探针通过了该精确形态的 provider 声明准入，首次 MemoryDocument lowering 在 `view((source))` 报 `InvalidModel`，未达可验证 SSA、LLVM 或 native；两层实参 `(source)` 和内部 Name 实测都标为 `Int`，声明 slot 和目标 Borrow 形参才是 `Int?`；同源事实不证明交付类型一致。严格探针拒绝冒充原入口 loan，默认入口仍拒绝。独立 Boolean（不窄化来源）作为条件时，隔离证明验证两臂真实转发同一个可空入口 loan：一臂经 `BorrowCall(view)`，另一臂直接 `BorrowReturn`；不创建临时可空包装。两种 Unit 布局的 SSA/LLVM、macOS native 四组合通过。后续 `21db46e8` 已在本地普通入口采用同一有界合同：声明预检和 Refine 共用源单元限定的凭据，只转发真实入口借用，不建可空临时、不改前端或 ABI；无实验开关。这一历史批次的原非空窄化仍为 UnsupportedNode。后续本地普通 Unit 支持固定的 `if (source != null) { return view((source)) }; return source`：准入核对同根判空与类型收窄、被调形参及真实交接；真臂转发原入口共享 `Borrow Int?`，不传窄化的 `Int`、临时包装或投影借用，假臂直接返回。两布局默认 SSA／LLVM 与 macOS 原生已验证；反向判空不获本凭据，错根仍报 L0162。后续仅测试的独立索引候选验证：没有候选时不读事实表，即便存在窄化记录；8→16 个真实函数、有独立窄化使用时，访问量各项最多翻倍。按完整源码单元和表达式标识匹配；未接入普通准入或发射。后序错误调用/return
不能发布一个并不存在的outer正常Return终止。owned参数（含Int）、普通val、owned返回
继续拒绝直接借用结果；显式borrow val的Copyable读取仍按已有独立规则处理。
引入[内联 Range 合同](#本地候选range-的内联借用来源)前，普通 Unit 的
`rangeView(id(xs), 0, 1)`（`id` 返回普通 Borrow）报 L0164：
同步调用的借用见证只为 Owned-result callee 发布，不能替代 Carrier 接管来源贷款的证明。
改动前，普通应用也可触发同一缺口：实际标准库导入 `koven.algorithms.take`，只有独立标准库源拥有
Range 原语权限；把其第一个实参写成 `id(xs)`（`borrow val part = take(id(xs), 1)`），
Rooted Unit 所有权在 `id(xs)` 报 L0164，未产生可供 SSA 使用的借用结果事实。
该调用形态需另证返回 loan 是 Range 生产者实际接管的 source，并随 Range 的真实结束边
释放；不能给现有同步事实补一个 `CallReturn(take)` 来视为完成。
已验证的原语嵌套 `rangeView(rangeView(xs, ...), ...)` 仍可用，不代表 DirectRange 实验已启用。

在已有授权的标准库 Range 原语环境中，可以先 `borrow val backing = id(xs)`，再即时
`read(rangeView(backing, 0, 1))`。双 Unit 布局核对 `RangeConstruct` 使用原 `id` 返回的 loan，
调用返回依序结束 metadata、Range、返回 loan、根 loan，最后才移交同一列表给后续拥有调用。
原生实跑读取切片中的元素并确认列表只释放一次。这是已有准入的新回归，不授权用户源码
直接调用 Range 原语，也不开放内联形式。将新 Range 绑定为 `borrow val part` 的普通 Unit
曾过早结束 `backing`，SSA verifier 因仍有 Range protection 拒绝。当前本地候选记录普通
借用存储的父依赖，在 `read(part)` 后按 child → parent 结束；未把父 View metadata 的
寿命等同于底层来源 loan。双布局保留真实 SSA、LLVM、原生切片值和唯一释放验证；
如果尝试在 `part` 的最后使用前移交列表，仍报 L0135。

普通应用的同步用法 `observe(take(backing, 1))`（先以 `borrow val backing = id(xs)` 绑定）
也经真实标准库验证。`take` 返回即结束仅用于 count 的借用；随后 `observe` 使用实际
View metadata 的借用，返回后按 metadata → Range protection → `id` 返回借用 → 原列表
来源借用顺序结束，才把同一列表交付给拥有参数。两个 Rooted 输入顺序均通过 SSA、LLVM
和 native；内联形式由下方的独立合同覆盖。

普通应用可用已公开的标准库接口而无需 Range 原语权限：先绑定
`borrow val backing = id(xs)`，再 `borrow val part = take(backing, 1)`。
分离的 app/stdlib Rooted 源只授权实际标准库；两种输入顺序核对真实跨源 `RangeCall`
消费 `id` 的返回 loan，结束 Range、返回 loan、根 loan 后才移交原 owner。macOS 原生
均读到切片值并按真实分配身份释放一次；此见证不覆盖直接 `take(id(xs), 1)`。
若再从 `first = take(backing, 2)` 派生 `child = take(first, 1)`，第二个 Range 建立自己的
保护 loan。真实 SSA 与原生执行验证：构造 child 后可以结束 first 的 metadata 和 backing
的借用，child 仍读取原列表中正确的切片，直到 child 结束才移交并唯一释放原列表。 已授权标准库生产者也可直接返回固定的双 provider 链 `drop(take(xs, 2), 1)`：两个实际定义都必须独立证明，链根必须是声明参数。双 Rooted 顺序核对父 metadata 与保护先结束、子描述符实际继承参数 loan 并传给普通应用；native 两次读取后才移动原列表。应用端不增生产者权限，错根、递归自证和提前移动仍拒绝。

实现入口为两套`borrow_call_use.rs`、`borrow_result.rs`、pending-call/drop-planner接线及
single`call_lifetimes.rs`/unit`borrow.rs`；普通多参数内部返回见[既有快照](multi-parameter-borrow-results.md)。
本片不表示完整M2B、任意表达式借用、receiver/Inout或完整NLL已实现。

## Protocol 4 局部生产核验

现行 refine 实例对同轮 Complete protocol 4 建立独立核验计划。catalog 原 action IDs、
callable 与 source-plan 实例先关联；真实 call-use 激活后，当前 binding 的 owner Slot 经
RootPlace/source Begin、BorrowCall result、consumer DirectCall、逆序 End 和 Named Drop
逐步关联。原 producer 唯一发出操作，核验器不重放清理。statement 标记随直线块合并，
SSA append 返回的真实 instruction/entity 身份闭合后才形成 receipt；Alias 不算指令，
已绑定实体不能因 Slot 重绑而替换。正常续点是 consumer 返回后的局部清理，不要求整个
函数最终 Return；outer Int/Unit 与邻接 plaincall 不依赖全函数指令数量。

Partial、Unsupported 和缺席没有 receipt，继续旧 facts；B owner ledger 保持独立。
Compatibility 路由与旧拒绝不变，不表示所有 frontend Complete 区域都已获 backend 准入。
仅观察成功 receipt 的测试接口不承担生产正确性。未迁 protocol 1/2/3、不授 source/callable
完整覆盖、不退休旧 oracle；验收与未运行项见 [SPEC-0341](../specs/active/0341-shared-lowering-core.md)。

真实 observation-off 的端到端回归由默认关闭的 `loan-observation-test-support` feature
提供：codegen 只转发既有 frontend 依赖，CI core 的codegen测试命令显式启用。隐藏同步
scope 用线程局部RAII仅控制真实planner的loan观察，owner开关不变；原off产品直接lower，
副本去catalog只用于旧facts比较，不是off来源。普通P4/B sibling的Basic rooted/memory
两输入已核旧facts、完整SSA/LLVM及B receipt等价，P4 receipt随真实catalog有/无；嵌套
恢复与线程隔离有普通测试，panic恢复仅编译。默认CLI检查的frontend/codegen/CLI三个
artifact均无features；这不是release运行证明。显式启用feature或all-features会编入该API，
`doc(hidden)`不隔离库代码；未调用scope时仍默认观察on，不提供正常生产运行时开关。

## 本地候选：Range 的内联借用来源

历史红测 `observe(rangeView(id(xs), 0, 1))` 曾报 L0164。当前本地普通 Unit 只在**宿主授权原语**且从已形成的本地 List owner 经具名普通借用返回、以整数字面量作边界、直接同步 Unit 消费（无线程转移）时支持该形态。
[端到端回归](../../crates/lang-codegen/src/ssa/borrow_result_contract_tests/range_custody_leaf_reference.rs)显式授权源，验证两种 Unit 布局和原生执行；不授予应用原语权限，也未默认启用旧 DirectRange 实验。已授权原语的 `own List<Int>` 入口形参直接绑定近例仍报 L0164，非字面量或计算边界同样不开放；不能借具名 `take` 路径扩展原语。
普通应用使用已证明的具名 Range 生产者，例如 `observe(take(id(xs), 1))`：来源是首个 Borrow 实参，count 是 Int 字面量；固定同步消费和显式借用绑定也允许读取已形成的不可变局部 Int，例如
`val n: Int = 2; observe(take(id(xs), n))`。两个实参都无命名或模式改写；真实标准库函数体沿原有证明与信任边界验证，可变名称及调用中计算 count 仍不开放。
上述短期消费不扩大普通应用的原语或 Range 生产者权限。本地 `e54304dc` 另在已授权标准库源中支持狭义表达式体 `firstViaBorrow(xs) = take(entryListIdentity(xs), 1)`：实际两条 Shared 借用均根于同一入口 List，`RangeReturn` 交付其保护链，不提前释放。双布局 SSA/LLVM 和 macOS 原生已验证：调用方读两次后可移动原 List，物理释放一次；同源块式近例仍报 L0164，不新增公开 API 或通用 ABI。

源限定 `RangeUseFact` 在正常结果到达实际消费者时发布两条不同的来源：普通 `id` 真实
来源 loan，以及 Range 消费 `id(xs)` 的实参 loan。这里不发布 `BorrowCallUseFact`：外层 Range 是 Carrier，不是同步 Owned-result 消费者。
范围之外或失败不发布链，默认同步 Owned-result 逻辑保持。Drop planner 搬运同一 backing
owner 到消费者返回，即使调用后无再次使用。Refine 由同一证明发出实际返回 loan 和 Range
操作，结束顺序为 metadata、Range、返回 loan、根 loan，再移交同一列表。未更改 ABI。

Mac 两种 Unit 布局验证了原语完整路径；实际 `koven.algorithms.take` 使用独立 app/std 源，
验证两种 Rooted 输入顺序。`take` 返回先结束 count 借用，实际切片使用结束后才释放列表；
SSA、LLVM 与 native 验证均确认切片值正确、列表只释放一次。Refine 按 Carrier 表达式建
一次索引，同一表达式证据重复时不采信，并复核真正消费者的实参。该证据仅属于本地候选，不等于远端 CI 已验收。

显式绑定 `borrow val part = take(id(xs), 1)`（同样可用不可变局部 Int 替代 count）另用绑定
合同，而不是伪造同步使用。count 借用在 `take` 返回后结束，列表借用则能跨多次使用
保持到最后一次使用。声明型 Range 的固定直线绑定也允许同一函数的 `own List<T>`
入口形参作为原来源，不把借用形参、捕获或原语当作同样的入口所有者。成功的
initializer 把已验证的两条真实来源 loan 交给同一个 `part`；绑定结束之前即使 `take` 已
返回，也禁止移动原列表。最后使用后按子先父结束，才允许后续交付或释放列表。该固定
直线路径也适用于已获授权的 Range 原语；多路径绑定、循环、计算边界和任意返回仍不开放。

同一原列表还可同时支持两条独立的内联绑定，例如第一条 `take(id(xs), 1)`、第二条
`drop(id(xs), 1)`。真实标准库 SSA 核对各自的原始和返回 loan：第一条使用结束后仅清理
第一条链，第二条仍可读原列表的另一段；第二条清理后才移交 owner。Mac native 确认两个
切片依次读取不同元素、同一原列表只释放一次。一个同步 Unit 消费者可以接收两个来自不同已形成列表的匿名 Range，两个独立来源都保持到实际消费结束；本地候选 `f0ad1f03` 另在默认普通入口接纳同根的窄形态：`take(id(xs), n)` 与 `drop(id(xs), n)` 必须是获授权的互补标准库操作，共用实际 List 根和同一个具名 count。两个 Range 和来源链独立，实际 `compare` 返回后按反序结束两链，再唯一释放共同列表。两种 Unit 布局和镜像实参顺序都通过 SSA/LLVM 和 macOS 原生验证，输出随实参顺序反转。同操作、不同 count、匿名常量或更高实参数未获该路径准入；保有同根借用时提前 move 仍报 L0135。同步 `observe(drop(take(id(xs), n), 1))` 也可让匿名父 Range 先结束、子 Range 继续保护同一列表；只限两层已证明的声明型来源。若把子 Range 绑定为 `borrow val child = drop(take(id(xs), n), 1)`，同一列表仍受保护，直到该绑定的最后一次读取。

直接迭代 `for (item in take(id(xs), n)) { observe(item) }` 只支持固定直线函数的单个循环、同步 Borrow 元素的 Unit 消费者，不借用绑定路径。count 在 `take` 返回后先结束，每轮先结束元素；实际 exhaustion 与唯一受限的 `if (stop) { break }` 各自结束 provider、Range、两层来源，最后释放原列表，共享出口不重复清理。不开放其他跳转或循环形状。

前端检查中的短 Range 交付只查本次表达式求值新记录的借用，再把实际来源直接交给接收调用或迭代，不为交接反复查找历史记录。未生成新来源时不会复用同一语法位置的旧来源；已发布的 Range 事实仍按表达式查询，赋值回滚同步撤销被截断的记录。
本地 `caacfe89` 将匿名 Range 的后序实参早退接入默认普通路径：同一无接收者的同步 Unit 调用前两个 Borrow View 实参各从不同、已形成的原 List 取得已授权 Range，最后一实参为具名 Boolean、真臂唯一裸 return、假臂 Int 字面量。两个来源只在同一真实早退和正常调用终止均齐全时发布。双布局 SSA/LLVM：早退不调用消费者，先右后左结束 Range 与两层来源，再各释放原 List；正常实调一次、结束两链，再按左、右移交原 List。`c8e1746c` 的默认入口 macOS 原生对照实际读 7／17，四次分配各唯一释放；既有单 Range 与普通同根互补双 Range 邻接用例也通过。后续本地无开关路径支持同一已形成 List 上、使用同一已形成不可变计数的互补 `take/drop`，两条独立链配一个所有者：早退不调用消费者，先右后左结束两链后唯一释放；正常调用一次，两链结束后唯一移交原 List。双布局实际 SSA／LLVM／macOS 原生已验收；同操作、不同计数仍拒绝，额外实参、派生或任意提前退出不由此合同准入。
本地 `3686fab0` 在默认普通路径接通混合实参 `paired(id(xs), take(id(ys), n), if (stop) { return } else 1)`：两个独立原 List，先普通 List、后授权 Range，调用者限单参数、非泛型顶层函数，恰好六条直接语句且调用后紧接两个原 List 的直接移交。双布局 SSA/LLVM 验证提前边无消费者调用，先结束右 Range 及其来源，再结束左借用，最后释放右／左原 List；正常边实调一次，结束借用后按左／右移交原 List。`828a0a93` 默认入口 macOS 原生验证实际读取左 7／右 17、提前边无消费者调用，两路径四次原 List 分配各释放一次。该合同只处理末位标量实参早退。
另有默认普通的实参之间早退限形：`paired(id(xs), if (stop) { return } else take(id(ys), n))` 早退时只结束左 List 借用；`paired(take(id(xs), n), if (stop) { return } else id(ys))` 早退时只结束左 Range 及其来源。两者都要求不同原根和单一裸 return，同根或额外控制仍拒绝。早退不执行右实参或调用消费者，随后依次释放右／左原 List；正常边才形成右侧借用、实际调用一次，再按左／右移交原 List。两种调用顺序均通过 macOS 双布局 SSA/LLVM、单布局原生两路径，四次原 List 分配各释放一次；未跑 Linux、全工作区或完整 CI。

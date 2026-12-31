# 所有权事实与数据流

> **性质**：当前实现事实 · **状态**：current · **读取时机**：修改 move、loan、capture、drop 或 validated ownership gate 时 · **唯一真源**：`lang-frontend` 所有权代码与测试；普通返回 origin 与 loan 边界见[专题](map-native-execution.md#普通借用返回与-caller-continuation)

## 分析入口与产物
D10 feature 的同次 source 账本保留原 planner root/visited-lambda 的规范化去重新增 Drop 批次（含空），逐源及最终全序核验；另以 source 批次原样对账 conditional receiver 义务、形成 scopes、sequential/Map 退出计划与原 owner scopes/loan ends/required exits/两类模板；这些观察不证明 callable/CFG/可达闭包或实例执行，错误或 deferred 不发布。另记录真正Function/Deinit/已visited Lambda的成功遍历flat Drop及conditional receiver新增批次（含零），保留全部字段并全序对账；conditional的preceding_drops原值是生产时同point已追加flat Drop数量，不按callable重编号。Function显式区分无body；skipped/deferred函数及未visited lambda缺席不代表不可达，错误/deferred仍不发布。该记录不借用owner-transport Complete，也不是每callable独立完整输出或CFG证明。实验源码另维护原loan逐项producer薄索引，Function/Deinit及Lambda实际body上下文保存恢复，assignment按跨source原Vec checkpoint同步回滚；只有与同次原catalog非空protocol1 Complete region及精确callable Drop批次闭合的literal call可关联，未知/缺失/零参数拒绝，不签发新的Complete或改变准入。下游实验桥复用既有temporary refinement receipt，仅在同次Unit最终verifier成功后核原action IDs/link、计划映射与实际Instruction/Entity全字段及block内顺序；逐assembly私有RAII隔离，原Compatibility路线另以独立记录消费实际选中的loan/Drop完整fact及其Begin/Drop实体与指令，支持两段纯literal调用的完整单entry拼接，额外动作/未知路线仍显式缺口。此域仅覆盖已有callable身份的plain计划region；现进一步核唯一完整entry block、全instruction及Entity集合（含Int call结果）、空参数ABI与Return空出口，排除额外动作/块/实体后才有caller正常退出闭合证据；仍不证明callee全图、运行时终止或一般CFG完备。 独立 BothArmsReturn 分支域另以原 catalog 双 path/action→实际 Function loan producer→既有 branch receipt→最终完整三块 CFG/实体/边连接，复用原 validator 与原 final verifier 发布；TailContinuation 保持原 route 成功但新域显式 gap，不把 live handoff 当 loan 结束。
单文件入口为 `ownership_checking::check_ownership`；`check_compilation_unit_ownership` 消费 validated typed unit，返回 source-qualified
`CompilationUnitOwnership`。两条路径使用各自产物的 ID，不能混用；旧 Single 对非已证 Copyable 的 Value receiver 报 L0170，不发布成功所有权计划，完整 owning receiver 由 Unit 提供；范围见 [SPEC-0392](../archive/specs/0392-compiler-layered-review.md)。[receiver 借用](receiver-borrows.md)记录预留/激活与 Shared Return 前缀结束的有界合同；[root 原子置换](root-ownership-primitives.md)记录 replace / swap 的提交与边界。[一级字段 replace](direct-field-replace.md)使用独立 field facts 与交换操作，已有有界本地和双平台验收。

Single checker初始化/运行与事实发布位于 `checker/lifecycle.rs`，声明检查归于现有 `checker/declaration.rs`，共享State/Flows与表达式遍历留根。公开 unit 入口委托私有 `compilation_unit/analysis.rs`。数据流按规范源编号二分定位引用、实参契约和接收者契约，保留源内原序。数据流在逐源根规划和本轮发布条件间复用同一不可变类型产物的有效性检查结果，各点独立检查诊断与延迟事实。Single/Unit drop表达式完整遍历分别在 `checker/drop_planner/expression.rs` 与 `compilation_unit/dataflow/drop_planner/expression.rs`，Unit place消费/访问检查在 `dataflow/place_access.rs`，共享state/helper留根且两套实现不合并；产物构造/筛选/查询/验证实现位于私有 `compilation_unit/product.rs`，结构字段与wrapper留根；contracts/capture/dataflow 与错误
清理顺序不变。独立 `check_compilation_unit_constant_ownership` 消费 `ConstEnabledTypedUnit`，
返回 `CompilationUnitConstantOwnership`；其 `validate` 仅在完整物化与短路事实存在时产生
`ConstEnabledOwnedUnit`。`is_compatible_with` 核对 typed 分析的 Arc 身份，等值重新分析不兼容。 [0357](../archive/specs/0357-string-when-ownership-facts.md) 的字符串候选清理由细化层在比较结束时消费。[可空主体](../archive/specs/1051-nullable-string-when.md)的 null 条件只需主体的分支清理。

私有 driver 已消费 unit typed constant use，跳过常量 initializer 与读取路径的 namespace/
declaration flow；String 二元操作数按每次读取的 temporary 生成析构事实。此路径的 recovery
保留专用入口来源标记（即使没有常量声明），基础 `validate` 拒绝发布 owned capability。
`UnitConstantMaterializationPlan` 保留 typed use descriptor 和 inline/String
temporary 类别，只由主 traversal 登记；按 source-qualified expression 去重、排序，错误或
deferred 时整体不可用。初始化器依赖、return/Abort 后读取不登记，动态分支保留原 expression
位置；双 source 的 11 类型互相读取与输入顺序稳定性由 driver 测试覆盖。专用产物提供稳定
列表与按 expression 查询，字段不可外部构造；其 recovery 视图不能转换为基础 validated
owned。表达式/控制流清理矩阵的实际证据记录于 SPEC-0226；此为 Phase 3 capability，
专用 native 已消费，六借用封闭交接见[流水线](pipeline-and-workspace.md#常量-owned-unit-交接)。

unit 常量 Group 将 loan、Value delivery、temporary drop owner 与 drop Span 归一至实际常量读取，保留实参 identity、调用及清理位置。
此归一不适用于普通 literal/variable/其他 temporary。直接 class 构造（仅透明 Group）读 Copyable 字段时，正常完成的 parent 以 actual receiver 的 AfterExpression / 原 construction temporary 清理；Refine 精确核该唯一事实，复用构造和字段借用，在 read/end 后释放 parent，避免通用 expression 提前消费该点。Borrow 参数保持原 CallReturn，未完成构造不新增 drop；普通 factory 进一步仅接受无 receiver 的 Declaration 调用、Owned 返回和实际非 nullable class；复用原 call 参数/CallReturn 路径，成功才登记结果 owner，Borrow/Carrier及其他形态不由此准入。该 Owned field receiver 若 typed 明确无正常后继且实际 call_may_dispatch=false，则仅降低原参数前缀、强制 Diverged；无父结果drop/owner/read。私有准入集合只在完整校验后登记同一call，并按原最内层lender授权其前缀ControlTransfer，不能扩到嵌套lender或普通无字段调用。直接class构造字段receiver的终止路径另要求唯一真实construction plan、完整source-order前缀delivery、root为空及精确Nothing终止operand；typed构造/receiver均须明确无正常后继。复用原construction前缀lowering，不建立父对象、不读取字段、不执行后缀；同一完整谓词也准入普通class构造语句、initializer与return前缀，成功后才标记迁移；函数整体drop/借用检查和正常构造root门保留，非class不由此扩展，兼容层实现未改。

unit String 插值将已完成求值的 MoveOnly temporary 保存到与调用共用的 pending 状态，
按插值 expression 隔离。正常完成在 `AfterExpression` 逆序释放输入；返回的外层 String 与
后续仍 live 的 named owner 不在此清理。return/break/continue 复用 pending 退出清理，
Abort 不展开；常量 Group 的 drop 仍归一到实际读取。

String 二元表达式在右操作数求值期间保留左 temporary 的 pending 清理义务，以及左 named
owner 和稳定 String 字段的借用保护；字段冲突按来源路径判定。正常完成在 `AfterBinaryOperands` 逆序清理，named 是否仍 live 以整个
binary 的后继为准。嵌套完成只解除自身保护；不继续的左/右操作数停止后续 drop traversal，
return/break/continue 清理已求值前缀，Abort 不展开。Unit construction dataflow 在无正常后继后停止后续参数处理，不能把不可达的 Nothing 后缀登记为 terminating operand；已终止但保留名义类型的嵌套构造仍不据此发布外层完整 plan，现有 Nothing 事实合同不扩展。

基础 Unit 共用类型产物的布尔正常结果。短路 RHS 提前退出时保留可达旁路，析构边仍为
0=求值 RHS 后正常完成、1=旁路。专用常量入口显式启用独立短路计划，空常量 unit 也启用。
`short_circuit_plan` 供遍历、活性和析构共用。常量模式以 Boolean literal、typed 常量值或
Group 决定 RHS，无需再次求值 initializer。动态计划保留可达旁路，编号为 0=true、1=false。
所有权流检查和析构规划用显式栈遍历短路两侧与 Group，逐节点恢复出口合并和清理。活跃性反向处理 RHS 后迭代推进左链。其余表达式与控制结构仍按嵌套递归，且所有权阶段不自开线程（产物含线程局部 `Rc<()>` 身份见证）；`kovenc` 与 lang-lsp 在 256 MiB 栈线程运行整条管线，使 parser 预算内的最深嵌套不溢出（[SPEC-0911](../archive/specs/0911-compiler-thread-stack.md)）。
仅常量入口发布实际访问的 source-qualified `UnitShortCircuitPlan`，与物化计划一起通过
错误/deferred 原子门禁。专用 owned 支持按 expression 查询，refine 与兼容 lowering 按计划编号消费清理。

专用模式由主遍历记录实际访问的 source-qualified lambda 集合；drop 前的 lambda liveness
预扫描、lambda body 清理及公开 closure/capture 入口均按此集合筛选，避免不可达 lambda
发布没有物化 owner 的 drop。初次 liveness 仍保留完整预分析，基础模式保持原行为。

两个 unit 入口均重新核对 source inputs、names、types 和 `TypeEnvironment` 的 owner identity。
基础 `validate` 仅在无所有权诊断、无阻塞 deferred 且非常量专用来源时产生 `ValidatedCompilationUnitOwnership`。
后续 `owned_compilation_unit_view` 核完整链并发布封闭六借用，保留合法 clone 及同 typed 重查；只读 facts、生命周期与 const 隔离见[普通交接](pipeline-and-workspace.md#普通-owned-unit-交接)。

## Place、binding 与 loan
unit 前端已消费 typed provider 并验证完整清理顺序，native 仍拒绝；见[unit 事实](finite-sequential-iteration.md#compilation-unit-前端事实)。普通 loan Partial 观察见[实际动作源](unit-loan-action-source.md)。
单文件 `for` checker 已消费 typed iteration descriptor，source 与 element 使用独立于 call 的
loan owner；显式 `this.field` 与裸字段共用字段 owner，source loan 覆盖两种写法；字段写入与 Inout 交付受当前 receiver mode 限制，lambda 内隐式 member call 也记录 `this` capture 并按共享能力检查；unit 的 If/When 返回分支尾值和 Elvis 直接交付操作数检查 borrowed closure 逃逸；可变字段的 Elvis RHS（含透明 Group）也按 escaping 交付检查，保留不可变字段 L0134 优先级和局部赋值路径；binding/component 登记为 non-owning，Copyable 字段 Value delivery 按 Read 处理；回边和退出边检查仍持有本轮 binding capture 的 closure，形成时保存被捕获的旧 closure 来源，非法存活报 L0137 且不发布清理计划。
escaping Elvis 的 nullable 左值在正常 Read 完成后消费既有冻结借用见证，保原释放点、已有 L0164 优先级和右侧检查；该诊断补充不将见证变为 holder 或 loan。 Elvis 结果仅聚合已发布操作数借用见证供后续诊断消费，未提升完整性 Coverage 或延长持有。 左侧为临时值时 MoveOnly 右侧[按移交检查](../archive/specs/1561-v1-nullable-owner-delivery.md)，未选中的边析构被移走的局部；含函数值的类型仍按读取。
drop planner 的 iteration 生命周期与[有限图、phi state、入边职责](../archive/development/ownership-planning-milestone.md#frontend-iteration)已分离；通过 iteration frame、shared capture 和具名 pending callee 保持 owner，并保存
临时 source 退出义务及完整结果/索引 backing container 的 owner 定义身份；索引求值期间提前退出与 provider 退出共用同一 backing 定义 ID；liveness 将 provider source root 纳入 backedge。break/return/耗尽各自
清理，continue 保留 source；nested jump 按 loop depth 选 frame，scope/return 按 binding 原声明位置逆序清理；OwnedValue 分开保存声明 Span 与当前值来源，重绑及条件合流不改变声明顺序；有限迭代校验见[顺序迭代事实与provider](finite-sequential-iteration.md)。

公开 `IterationOwnershipPlan` 按 statement 查询，保存 typed descriptor、shared source target、
具名 shared bindings 及独立 exit plans。退出动作按实际规划顺序包含 owner drop、call/capture
loan end、binding/element end、FinishProvider 和 source loan end；nested return 的各关联计划
提供同一个 point 的等值完整序列，只执行一次，不再重复消费平面 drop 列表。break 在自身
ControlTransfer 点按循环后继 liveness 释放 dead named owner；`LoopExit(for)` 仅表示耗尽。
`closure_flow` 在 MoveOnly binding/已知 lambda 有限域求 header/exit 固定点；稳定 header 再发布
内层摘要。空来源保留 opaque owner；有限 lambda 来源图按 lambda identity 去重并随计划发布；每个图节点另保留完整已检查 capture 声明顺序供逐实例释放（包括未进 phi 的 Copyable/shared），`sources` 仍只承载已跟踪 phi 来源；phi 来源布局和入边显式带该图节点索引；先在有限图上计算每个 binding 的可达捕获槽，且在递归图上也可登记有限的 phi owner、capture 布局与 binding 可用性，每个 phi 直接记录有限图根节点，内部 header/exit 根 phi 留给 body 状态读取当次 owner；递归图也按可达节点分配一次 selector、source owner 与原始捕获位置布局；根可达环的 binding 跳过树形来源展开，独立非递归 binding 保留树形事实，owned 捕获的已知内层环境仍按有限来源树分配独立槽。入口、单次 body 的 fallthrough/continue/break 记录实际 owner 入边，耗尽从 header 槽转发到 exit；body 已从 header phi、后继已从 exit phi 建立符号状态，离开词法 scope 的 captured source 另存延寿义务。多个环境借住同一实际 source 时，各 phi source 槽在 capture loan 结束后发布按动态实例查询最后借用者的选择，再以此保护 drop；外层路径条件保护 phi 派生状态和耗尽入边，未进入循环时不读取其 selector。静态 lambda 来源出现递归捕获环，或循环 phi 需要运输紧邻 callable 环境中的内层 closure 实例而当前入边无法关联时，checker 分别发布 deferred 并原子清空本次 drop plan；递归路径内部的有限节点布局不会作为可执行事实发布；入边保留根值、根来源与每节点 selector 写集，未解析的后代 selector 暂写 false（内部占位，不证明实例缺席），capture_slots_to_clear 为空，不把后代槽展平到 phi 写集。同一静态 lambda 节点若经不同捕获路径出现无法证明互斥的环境候选，也原子 deferred；相同捕获位置的候选不触发，header→exit 独立 presence 可能使原本互斥的菱形暂时延期。Phase 4 尚未执行该选择、循环动态运输和清理。
同节点不同捕获路径的并存环境在内部入边保留根 owner、可用性及各捕获路径的来源 presence；根和后代的来源读地址仍指向当次根实例、捕获路径和原始槽位置，但省略目标 phi 捕获槽清单及展平来源写入。仅供实例寻址的来源槽不会由 `transport_value()` 暴露为可直接复制的静态 phi 值。内部 shared 双实例回放已按形成快照、Entry/回边/出口的当次句柄与实际捕获边写入完整存在位，并求值早期 loan end 和返回点清理；第一循环的 source 出口 phi 因已由子环境借用而缺席，source 实例仍供两条 loan 在父环境释放时结束；公开动态运输与实例级释放仍未交付，相关计划整体 deferred。递归循环中至少一个根候选能沿 owned 捕获边到达环的 phi owner 在内部以 `ReleaseClosureInstances { layout, root }` 取代普通 `Drop`；不通向环的独立 phi owner（包括仅被环捕获的叶节点）仍走普通 `Drop` 与 capture loan end，移动到新绑定或被外层环境捕获后仍按 owner 选择相应动作；根条件与析构点保留；每层按实际 owner 及快照来源布局 owner 抑制根动作覆盖的树形后代清理；条件快照内部保留原 owner 版本与互斥条件，根动作只覆盖对应 phi 来源，普通分支仍保留子清理。纯 owned、全部捕获均在有限图内的无环父环境，若两个直接槽可持同一 lambda 的两个实例，也在预分配时选择根实例动作；含未跟踪捕获（包括 Copyable shared）的路径保留树形 loan-end，条件菱形不按静态重复节点误归类。逐实例释放仍缺，deferred 阻止发布，Phase 4 显式拒绝该动作。此为 SPEC-0211 的实施中事实：错误或 deferred 阻止公开计划，已检查 provider 未被 drop
traversal 完整覆盖时集合整体不发布。循环 phi 入边另按有限布局发布每节点一条 `selector_writes`，缺席节点明确写 false；`root_sources` 以有限图根节点、来源 owner 和旧状态条件关联已知根候选；递归链中后代存在位也可能让多个候选条件为真，测试回放再以当次来源句柄的 closure 身份选唯一根，树形 `origin` 和 `environment` 保留各自捕获路径的局部条件，不再为了合并 selector 条件而复制到别的父路径。递归、同节点多实例并存，或可达捕获节点存在已知/opaque 合流及有来源的多候选时，入边标记 `CapturedInstances`；此时 `selector_writes` 只是静态候选，不能直接当作实际存在位，必须从选中根的当次实例沿已保存捕获槽判定可达节点。内部同 lambda 双子实例、条件菱形、条件 seed 重绑、递归自链、含未跟踪 shared 捕获的递归链、交替链、双递归根条件快照及同 lambda 普通/phi 根快照夹具已按真实形成槽在 Entry、回边与耗尽边回放该判定，递归自链、交替链与条件 seed 另覆盖 continue/break 入边；只有标记 StaticConditions 的入边仍以静态条件回放选择位。跨循环的直接 phi 来源从旧 phi 根选择位按 lambda 身份写入新入口根关联；跨循环 File 父根夹具已用当次 closure 句柄与保存的 owned 边回放两条递归循环的 Entry、Fallthrough 和 Exhaustion；无根布局的普通 source phi 也在测试内以表达式来源的值句柄随入边运输，并在 shared loan 结束后消费 source drop；条件快照还以独立 `value_inputs` 记录完整 RHS 的保存前 owner 版本及条件，复制所选 phi 根选择位，Snapshot 作为新入口来源保留原 phi owner 与重绑定根条件；同 lambda 的普通候选仅在来源布局 owner 相同的情况下与该根关联去重；根关联尚非完整的实例运输：无环 binding 的入边生产者仍按路径递归构造后代来源，Exhaustion 的嵌套环境条件仍不能从实际父实例捕获边恢复。lambda body 已独立规划 liveness、参数 owner 和局部
drop；循环栈与 scope 不继承创建点，未使用的 owned 参数在 `LambdaEntry` 清理，checker 和
drop planner 都按 Consume 交付尾值。返回值、Inout 根/字段/元素存储、Value 实参与构造参数
在实际 If/When 交付分支中检查 borrowed closure 逃逸，分支内声明也参与检查。纯递归 phi 来源经条件 RHS 合流时，即使没有树形 `result_closures`，内部 planner 仍从已知 phi 根建立 Snapshot；`value_inputs` 保存完整 RHS 的旧 owner 版本，根选择条件复制后由第二循环 Entry 关联同一个 Snapshot 句柄与各有限图根节点。同循环新 closure owned/move 捕获可释放 phi owner，且其 lambda 属于该循环有限图时，形成 owner 也成为实例释放根；直接 RHS 快照保留该形成来源，条件 return 从当前具名 binding 发出一个根动作而不重复释放旧 phi 捕获。图外 closure 同时持有不同循环递归根时，内部根动作选 File 布局，按当次实例的 closure 身份读取单文件已检查 capture；快照来源与紧邻环境捕获按实际来源槽追溯，不能凭父 owner 的其他槽误分类；循环内根仍用 Iteration(statement) 布局。生产逐实例释放未接通，递归 deferred 继续阻止这些内部事实作为公开可执行计划发布。测试专用 `iteration/instance_replay.rs` 已独立消费候选 DropPlan 与公开 capture，执行 owned 自链和交替链的形成、快照、binding 提交、phi 旧状态复制、完整退出及 Iteration/File 释放；Named 根按 target 定位当次 binding，并沿实际 snapshot 来源验证 owner。双递归根条件快照也已接入同一消费者，覆盖两支选根、跨循环 0/1/2/7 轮与耗尽/continue/break/return，验证分支释放未选链及调用入口后选中链仍存活；提前至 CallEntry 的释放变异被拒绝。并存 owned 双子实例及普通 MoveOnly 资源也已在同一消费者覆盖两个循环各自的退出；展平 phi 槽从旧实例地址读取后并行提交，按活实例核对完整写集，captured drop 读取真实槽并验证必需别名。并存 shared 子实例也在同一消费者覆盖两循环的零轮、多轮及各自退出；形成时保存源句柄并建立逐实例 loan，源 phi 缺席后保留源义务，按根地址结束所有借用后才释放源。loan 候选在实际 closure 布局不匹配或路径槽有明确 Move/captured drop 消耗记录且无同点释放边凭据时跳过，其余缺失路径或匹配布局的槽仍失败；最后借用者查询的未选中路径写 false。同点内保留已释放边和 loan 源的读取凭据。header 的 shared 源输入按 source phi availability 拆成互斥 named/retained 路径，修复第二循环 return 漏清理。递归自链/交替链的 shared 具名源和 Copyable 参数也已接入独立消费者的零轮、多轮及各退出；按完整捕获布局逐实例结束 loan，参数 place 只参与借用账本而不取得析构义务。递归 phi 的有限 held_sources 摘要随条件快照运输，保留仍被链持有的具名源出口 phi；摘要不是根 capture 槽，不生成静态后代 loan-end。根动作后重新检查其他环境的持有关系，再清理可结束的具名源；耗尽入边使用出口清理后的 version 条件防止零轮源复活。双递归根条件快照的无 shared 源、同源及不同源模式已在独立消费者各覆盖 168 组两循环退出场景；分支先释放未选根，同源仍由选中根持有，不同源仅清理对应已结束全部借用的源；首循环 return 不进入快照及第二循环。篡改 shared 来源为另一源句柄的反例被拒绝。跨循环 File 父根已在同一消费者覆盖纯 owned、循环后 shared 子环境、循环前单/双 shared 子环境的 896 个参数组合，包括两循环各自退出、父根条件 return 及完整函数收尾；Pass 从稳定 callee 的唯一可用 owner 传递实际函数值；可证明时附带唯一 lambda，否则保留动态入口。参数求值后复核同一 binding/owner，mutable 及已消费 callee 不发布。Bind 以实际实例建立调用期环境别名，返回恢复映射。File/Iteration 根遍历保留同点已释放边，并生成按实际 loan 结束顺序排列的 root 批次；完整外层 owner 收尾后，由 ReleaseRetainedClosureSources 恰好一次消费 source/last 凭据。根覆盖的有限 retained TestLast/Drop 不再同时发布，独立树形路径仍保留。最后借用者查询读取实际环境实例/槽在 loan 结束时保存的 source 与 1→0 结果，防止兄弟 loan 全结束后延迟查询同时选中；凭据在清理点结束后清空。错误 lambda、漏 Pass、调用入口提前释放及函数末重复释放变异被拒绝。直接 outer→inner 紧邻环境新增相同 896 组矩阵，实际消费内层从外层槽 Move 及两级调用；显式消耗记录使外层析构仅跳过已移空槽，漏形成仍失败。Lambda body 仅携入环境树实际涉及的 retained source metadata，内层释放可在自己的接收槽完成源清理；caller 不沿已移空路径再次读取。循环前 retained 源先于 outer 释放，仍具名的循环后源在 outer 返回后清理。条件 seed 的两个选择、自链/交替链及无源/具名源/Copyable 参数模式也已在独立消费者覆盖 192 个退出组合；同 lambda 普通/phi 快照以真实循环元素选择赋值，覆盖 168 个两循环退出组合，源码级模型核对替换旧链、未选链及选中链的精确释放；同 lambda 句柄互换的故障被拒绝；替换 RHS 完成点前后分别核对旧链存活、旧链释放及新 binding，整组延迟 Drop/Commit 至分支出口的变异被拒绝。File 父根在循环前条件选择两个 shared 源之一，直接/outer→inner 路径也已在独立消费者覆盖 896 个退出参数组合；未选源在分支完成时释放，选中源在最后 loan 结束后由实际路径清理，删除内层选中源清理的变异被拒绝。递归 retained source 现已覆盖完整跳转回放矩阵：前置循环 0/1/2/7 轮正常耗尽后转移源义务，并扩展前置预热循环支持 continue 与条件 break 跳转边（新增 scoped_source_warmup_jump_matrix 覆盖 3 种前置出口 × 4 种第二循环出口 × 0/1/2 轮次 × 3 类 source 共 324 个动态用例）；源可为普通资源、持 owned payload 的 closure 或继续 shared 借用 retained payload 的 closure，并覆盖单/双兄弟借用。动态配对只消费本根结束当刻 last=true 的 retained 义务；closure 源以 File 布局释放后继续按新凭据级联，未选根保留空批次，漏配对/重复配对均失败。phi 缺席但仍有 capture loan 的旧具名源转移唯一析构义务，不立即 drop；Shared closure source 保留句柄但不沿 owned 图运输其子环境。跨轮旧环境已覆盖 32 组实际调用：两种交替选择、0/1/2/7 轮、Borrow/owning 来源及可选 Copyable 捕获，形成新环境后调用旧环境并转移其子捕获；条件/shared 紧邻子闭包由接收环境的 File 根释放，避免普通 Drop 漏 loan。Borrow 来源消费公开产物，owning 来源仍由 AmbiguousClosureInstanceTransport 原子阻断并只回放候选事实；nullable 提取已发布动态 Pass，但尚无 nullable 全路径回放；普通父包裹递归子根的独立排序源码用例尚缺。

iteration source 以 place 求值后显式建立 Shared loan；temporary-container element source
沿 Index/Group 链定位实际 backing owner，source target 与退出析构指向外层 temporary；Unit 同类查询逐层核 source-unit，并供 Copy/Value、Borrow/Inout 与 L0136 来源标签复用，不把中间 element view 当作 owner。六个比较、`+` 与插值中的 MoveOnly 元素（`dataflow/element_read.rs`）先按 place 求值地址，再以运算或整个字符串为 consumer 发布 Shared loan，容器析构推迟到该 consumer 完成；原生由 `refine/element_operand.rs` 按操作数取回同一 loan。
Index 求值前登记已求值 owner 的 pending 义务，提前 return 清理，Abort 不展开；正常完成
后由调用者或 provider 接管。Single/Unit 的 named source 连续 Index 保存完整路径，按逐层 alias
与前缀保护 owner；`element()` 仍是末项。Unit nested receiver lowering 仍拒绝，新增回归未运行，见 [§103](../specs/active/0341-shared-lowering-core.md#103-unit-具名多层-index-place-完整路径2026-11-05)。控制结果先赋给
局部别名后，checker 按 AST index 排序合并成功分支的 closure origins 与潜在 capture loan，
按后继 liveness 释放已死 binding。控制结果和每个 pending call 独立持有其所需 origins。[元素赋值](../archive/specs/1072-v1-nullable-unit-element-writes.md)在正常写入前保持目标容器根活跃，提前退出仍按实际转移点清理。
callee/较早实参的 capture 保持到对应调用完成或退出，不因后续实参的控制表达式提前结束。
capture 输入关联 source 值或紧邻环境的静态捕获槽 ID，按 closure 定义、capture source 与已检查捕获的首次引用序号注册；创建条件不变，流动条件随快照复制，同源多版本共享槽布局但保留各自条件和值；已形成环境可由 `closure_capture_edges` 查询目标槽与形成输入，同源条件版本共槽、紧邻环境的来源槽与目标槽分离；`CreateClosureOwner` 后发布逐条 `SaveClosureCapture`，指定按条件从形成前来源写入目标槽；已形成环境的 captured drop fact 标出接收槽，快照保留原布局定义，递归析构保留槽身份；已发布非递归 phi 的候选槽按根 phi owner、lambda 与 source 在有限可达图中注册，同源候选与嵌套来源分别定位，入边 source 同步标出来源槽与接收槽，binding 入边列出目标 phi 必须清空的完整捕获槽；消费时仍须检查当次实例是否持值；owned move 捕获的内层环境来源按 capture source 关联并随外层环境保留，lambda body 可恢复 leaf closure 来源，释放时递归结束其 loan，source 析构前递归检查 shared capture；同点兄弟 loan 逐条保存结束时的最后借用者结果，last-capture 选择可后置查询，候选 source drop 在全部 loan 后发布；跨循环 phi 的非递归内层来源已形成显式入边关系，动态实例运输仍待 Phase 3。
source 版本随 Name/`!!`/Elvis/pending Value 运输；Elvis 的 Index 临时 backing 独立清理。when 独立选择；窄版 Phase 4 closure bridge 对非恒真或紧邻环境来源的 owned move capture 提前拒绝；循环 phi 与 `for` native 未闭合。phi source 的 `input.value()` 保留候选或转发来源，根层 `transport_value()` 给出入边复制应读取的候选当次环境 owner 和已形成捕获槽；前端单候选 Entry/Exhaustion 回放验证紧邻外层槽 move 后从内层实例及 header 布局槽读取，且复制后消费旧 root 句柄；条件双来源两轮回放亦按 Create/Save 动作保存当次实例，从形成槽或 header 槽读取，再并行提交并清空未选目标槽。Phase 4 尚未消费该查询，递归实例运输与释放也未交付。
phi 入边的环境候选另发布 `instance_root` 与原始 capture 位置路径，过滤未跟踪 capture 不改变位置；根层 `transport_value()` 仍可读取形成槽，嵌套来源返回 `None`；根层和嵌套层的 `transport_read()` 均给出已登记的实例地址与来源捕获槽，须在入边复制前沿根实例保存的捕获边定位实际来源实例，再按来源槽位置读取。并存候选按静态根 owner 与捕获路径共同区分，同路径的不同静态根不会误合并；同一定义跨轮的动态实例仍须另行运输；同节点多路径与递归 capture 的 deferred 保留；紧邻环境门禁已严格收口（F2/F3/F4 缺陷修复）：`descendant_expandable` 仅检查 tracked 来源（要求至少一个 Owned Move 且无 Shared 借用输入），与 `drop_closure_owner_inner` 的展开条件严格对齐；`readable_from_parent` 严格核对候选快照选择位与 `IterationPhi` 身份并保持互斥条件注册。紧邻环境对条件 leaf 与静态唯一 owned descendant 的过度阻断正式解除，公开套件中 4 项相关测试已全部激活并通过；仅在存在真正未展开 owned 后代或缺少父快照时才保留 `EnclosingEnvironmentCapture` 阻断。同一父 capture 的多个已知子来源中只要有一个持有 tracked source，或任一已知子来源可能与 opaque 值合流，frontend 就因父实例选择位尚未运输而以 `AmbiguousClosureInstanceTransport` 原子 deferred。opaque 可能性由 MoveOnly 结果、局部绑定和控制流合流传递；有限 capture 边另发布 `may_be_opaque`，表示已知 owned 子节点列表可能不穷尽。独立消费者仅在该边允许 opaque 时保留未列出的实际子句柄，不下探其内部或冒充已知节点存在位；known/opaque 空子闭包合流已覆盖两分支及 0/1/2/7 轮的 Entry/Fallthrough/Exhaustion 和函数末清理，删除标记、图中存在但当前边未列出的 child 两类反例均被拒绝。此证据不覆盖 opaque 根、opaque payload 析构或 File 动态释放，公开 deferred 保留。递归释放规划的内部 `Captured` drop 与 `EndCaptureLoan` 现分别携带父环境根及原始 capture 路径；前者再由 capture slot 指向子值，兄弟路径不会共用同一实例地址。`EndCaptureLoan` 对已跟踪 source 还给出当次实例的 capture 槽，非 owning place 可无 phi 槽；`TestLastCaptureLoan` 与其保护的 retained-source drop 必须携带所在环境实例地址和 source capture 槽，可沿已保存边读取当次 source。静态 source owner 仍用于前端状态合流和选择定义，codegen 尚未消费这些地址或实现按动态 source 值的借用计数。这组事实不等于完整的实例级释放或 native 运输。形成快照的 selector copy 可额外记录紧邻环境的 capture 来源值；仅在 leaf 子来源自身快照持有该 selector、父环境本身不用它且来源槽唯一时填写。同一 capture source 的可达条件版本若指向不同环境值，或未覆盖当前路径，则不从首个输入臆选来源位置。形成动作先从当次父环境捕获槽取得值，随后快照复制从新环境已保存的接收槽读取选择；这不表示该槽已在 phi 或 native 中运输，条件 leaf 的延期仍保留。内部释放遍历仅在紧邻环境的静态子来源唯一、其直接输入含 owned move 且无 shared capture 时沿接收槽展开后代 drop；多候选与直接 shared 来源仍不推定，父槽未被已知子来源覆盖的条件保留原 drop，循环的公开计划继续受 deferred 门禁保护。Lambda body 的 `LambdaEntry` 首项另发布 `BindClosureEnvironment`，声明调用 ABI 传入的当次环境实例绑定到 body 的静态 owner，随后才执行同点未使用 owned 参数的 drop；调用点现仅对当前路径保证唯一版本及其来源可用的不可重绑具名 callee，且实参后该 binding 的原 owner 在当前路径仍可用时，发布 `CallEntry` 的 `PassClosureEnvironment`，将已求值实例交给该入口；条件 leaf 内部回放已消费这对事实。可变 callee 与复杂表达式没有独立持有事实，仍不发布调用端传递；Phase 4 未消费这些动作。

binding 能力由声明和参数 mode 决定：Owned、Shared 或 Exclusive。place 由 root symbol、field path
和 container element identity 组成；冲突判断基于 place 重叠，不依赖源码字符串。两入口的整数索引身份复用[精确数值解码](names-and-types.md#数值字面量解码)：等值不同拼写形成同一 Known identity，不同值仍证明 sibling 分离；动态索引仍为 Unknown。 下标读取的接收者若是字段、元素等投影，求值下标期间登记在流状态里：重叠的改写或独占借用到达下标的正常出口时报 L0135，提前离开的路径不受影响（[SPEC-1523](../archive/specs/1523-v1-accepted-source-lowering.md#后续更新)）。

Borrow 与 Inout 调用分别建立 shared/exclusive loan。loan 在调用或 capture 生命周期的确定边界结束；
派生 field/reborrow loan 活跃时不能提前结束父 loan。字段赋值同时检查可变性、receiver 能力和 active
loan，普通源码违规形成所有权诊断。Unit 对无 stable place 的字段 Consume 仍按真实 Field descriptor 的 MoveOnly 能力报 L0132；仅在 receiver 正常返回且未新增错误后检查，不影响 Borrow/Read、Copyable 字段或发散前缀。
已选EnumCase构造按实际operand建立Temporary loan；single place查询排除真实construction，真实同名binding/field仍为Place。
MoveOnly Group保留内层构造owner与外层operand的调用期loan/CallReturn清理；`&E.C`沿类型类别报既有L0122，缺失descriptor不授予借用成功。

## Value delivery 与构造

每个已选择 call argument 和 receiver 都归一化为 source-qualified contract。Value delivery 明确区分：

- Copy：源类型满足 `Copyable`，源 binding 保持可用；
- Move：消费 named/root place，后续使用被拒绝；
- Temporary：消费本次求值产生的 owner。

构造、container、Rc、assignment 和 return 复用同一 delivery 模型。Rc 载荷及字段的共享实参以最外层相关 owner 为借用根；嵌套 Rc 的每次读取与 retain 保留各自的操作记录。复制读取的临时句柄沿外层表达式清理。短路右侧只在部分续行路径形成的临时句柄带条件清理标记，仍按求值逆序留至同一外层边界。共享实参的临时句柄保留至调用返回或放弃调用的控制退出边。求值若无正常续行，只发布已完成前缀的 effect 和实际终止实参。未完成的构造没有根析构义务。任一所有权错误会清空 executable loan/delivery/drop facts，避免后端
消费部分成功状态。

`!!` 的操作数消费不受外层实参 Borrow mode 改写。单文件入口读取 typed assertion descriptor，
Copyable inner 使用 Read，MoveOnly inner 使用 Consume；unit 入口复用按 Copyability 分流的消费检查。
两条路径的 liveness/drop 同步整体转移，借用提取结果时由 assertion temporary 在 CallReturn 析构。
单文件 `NonNullAssertionOwnershipPlan` 保留 typed descriptor 的唯一求值身份和来源 place，
分别发布 non-null Copy/Consume 转移与封闭 null Abort 效果；失败边没有 take、正常后继或 unwind
cleanup。不可达 assertion 不登记，任意所有权诊断清空全部计划，发布顺序按 AST identity 固定。
`CompilationUnitOwnership` 提供 source-qualified `UnitNonNullAssertionOwnershipPlan` 与按 expression
查询的接口，直接消费 unit typed descriptor。赋值失败回滚本次提取计划，任意 ownership 错误清空
全部计划；缺失或不一致的 validated descriptor 返回内部阶段错误。两条路径的结果仍由普通
drop facts 管理；这不代表 Phase 4 lowering 已接入。

单文件与 unit 在 loop 正常回边和 continue 边检查 moved owner 是否仍在下一轮 live set 中，
重复消费产生 L0131；break/return 不参与回边检查。显式 `loop` 的 header 从空集求固定点，
退出后的使用经 break 边传播，允许每轮先重新赋值的 owner。普通 whole-root 赋值无需读取
已移动旧值，成功后恢复 binding；普通根变量 `=` 在RHS及capture/loan检查后补readonly L0134，字段、元素和复合赋值保持原检查（[0325](../archive/specs/0325-simple-variable-assignment-types.md)）。

## Capture、Transferability 与 drop

Single/Unit 共用 capture scope、同源 Span 包含与 Transferability 合并，保留类型求值和身份适配，按 lambda/source binding 发布。Unit 数据流按 source-qualified lambda 索引捕获，形成、逃逸、跨线程、循环检查与 factory 返回归类共用索引，保留原发布顺序。 隐式/显式 lambda 参数模式、结构化 Transferability 与编译器绑定跨线程 effect，以及隐式字段和 member-call 的原 `This` 捕获消费者使用双 Unit；Shared capture 最后使用后的原三源消费者亦经双 Unit，保完整 CallReturn drop 表的 closure/item 身份、顺序及实际调用点；这是 drop 合同，不替代 actual loan-end 见证。未标 receiver 的字段写入保留原 Single L0135 负控；同源 Unit 观察到 readonly L0134，记录拒绝检查顺序差异，不宣称该项等价。
普通 closure 借用 capture，`move` closure 按 Copy/Move 获取 owner。跨线程检查完整环境的 `Transferability`。Unit 为可达的 Copyable 局部根和可验证的具体 MoveOnly 根建立独占 capture loan，冲突报 L0135。MoveOnly 根在 RHS 正常完成后发布 `BeforeReplacement/ReplacedCapture`，捕获根由调用者持有。未证明的环境运输由 L0164 限制；SSA 以[持久根槽](../archive/specs/1570-v1-bound-mutating-closures.md)承载独占环境，不能再被另一个闭包捕获。[捕获根替换](../archive/specs/0392-compiler-layered-review.md#50-r3-moveonly-捕获根替换)

反向 liveness 产生 source-qualified drop plan，覆盖参数、local、temporary、replaced value、container
element、constructor root 和 closure environment。独占捕获入口按已验证的来源在 BranchEntry 清理。drop point 还包括最后使用后、replacement 前、
branch/loop/control transfer、return 和 callable 退出；复合 owner 按逆构造顺序析构。

两入口的 `when` 条件沿未匹配路径检查；`WhenAlternativeMatch` 在真实匹配边清理独有 owner，
不以 body 状态交集丢弃析构义务。[函数尾 Unit when](../archive/specs/0935-enum-payload-consume.md#函数尾资源分支补充) 的具名资源 subject 若仅在部分显式继续边存活且应最先析构，可在这些边以 `BranchExit` 清理；非尾合流不据此提前析构。[非尾直线后续](../archive/specs/0935-enum-payload-consume.md#非尾资源分支的直线后续)复用 C1 静态输出证明逐句登记，仍由唯一词法退出点按原逆序清理。多个事先独立构造的资源沿两边保持原身份，Refine 比对完整析构序列及互异槽位后再释放唯一条件 owner。Unit 的 `UnitNullableWhenOwnershipPlan` 连接同轮 typed descriptor、
entry body、真实 use witness 与已完成 call-argument contract，不复制 move/loan 状态机或伪造 owner。
source-qualified reference/generation 与实际 assignment 身份约束 view、Borrow/Consume 和 drop 关联；
替换后的新根不能沿旧 witness 取得提取资格。失败与回滚清除相应计划，未消费 temporary 仍由真实 drop facts 清理。
单文件原 plan 保留 body/alternative 提取区分；Nothing 无正常出口，Abort 不展开析构。收窄 case 的单层 MoveOnly 载荷作 Elvis 左侧时按消费求值，求值左侧即取走 subject，不登记延后事实；借用枚举的 case 载荷可作 `borrow val` 来源，借用是 case 借用的子借用（[SPEC-1592](../archive/specs/1592-enum-payload-elvis-and-borrow-binding.md)）。
`ownership_nullable_when` 的双 Unit 入口直接验证分支后继、Copyable 参数权限、
合流后的同根借用、循环存活、退出与正常清理。Single 仍保留提取位置和条件 owner 见证。
显式 borrow initializer 的 handoff 观察真实退休的辅助 Shared/Exclusive owned 根及同 call/argument 实际 pending Shared 临时 owner 对应 tokens，来源仍为 Shared 并继续交接；Exclusive 只用于正常辅助退休，不扩 source transport，见 [Exclusive 辅助片](../specs/active/0341-shared-lowering-core.md#shared-来源借用返回的-exclusive-辅助结束2026-11-10)与 [辅助观察](../specs/active/0341-shared-lowering-core.md#借用返回的辅助实参结束观察2026-11-07)与[临时辅助完成片](../specs/active/0341-shared-lowering-core.md#实际临时辅助-owner-的借用返回结束2026-11-10)。实际 source token 另通过 `borrow_call_transports()` 交付同步 consumer，正常返回按 consumer→source 退休；或经 `borrow_binding_transports()` 保留至显式局部 binding 实际终止；[透明 Group initializer](../specs/active/0341-shared-lowering-core.md#透明-group-借用初始化器的真实交接2026-11-10)仅归一化内部调用索引，保留公开 initializer 身份，正常交接与 Return 放弃前缀均使用原 source token。`borrow_forward_transports()` 另将真实 Shared 参数 source token 交给实际 wrapper 返回；[循环内转发](../specs/active/0341-shared-lowering-core.md#活动-provider-外部-shared-来源的循环内转发2026-11-10)按全部活动 provider 的记录根及已验证 alias origin 排除来源重合，结束的 frame 不阻断后续交接。[显式双臂返回路径证明](../specs/active/0341-shared-lowering-core.md#显式双臂返回的独立路径证明2026-11-11)独立区分 TailContinuation 与 BothArmsReturn，后者核两臂真实返回清空且无存活 continuation，后端 receipt 必须无 join/fold，旧 tail 仍强制其真实 fold。[不同 callee 两路径片](../specs/active/0341-shared-lowering-core.md#同根不同-callee-的独立两路径证据2026-11-11)允许两臂分别调用不同声明，但各自仍独立核单 Borrow String、Parameter(0)、原根与真实调用身份；不扩展嵌套或多源。[有限三叶 lineage](../specs/active/0341-shared-lowering-core.md#有限三叶的实际父边-lineage2026-11-11)另从真实内外 entry 与独立 acquisition→handoff 句柄发布 Partial 路径链；lineage本身不授予完整性；[独立三叶关闭证书](../specs/active/0341-shared-lowering-core.md#有限三叶内外终止与全部叶关闭证书2026-11-11)另核两层真实条件、各叶return清空、内层关闭凭据消费及函数seal/close，仅严格三叶region可Complete；[三叶实际 receipt](../specs/active/0341-shared-lowering-core.md#有限三叶实际-codegen-receipt2026-11-11)另核真实5块、2条件、3调用/返回和每叶完整父边source映射，经原最终verifier成功才原子发布；[镜像三叶](../specs/active/0341-shared-lowering-core.md#镜像三叶的有限路径扩展2026-11-11)以显式拓扑分别绑定 T/FT/FF，先证实际第一叶关闭再进入内层，outer join消费inner关闭凭据，[固定四叶前端证书](../specs/active/0341-shared-lowering-core.md#固定平衡四叶的前端关闭证明2026-11-11)另用25阶段核两个内层关闭凭据及TT/TF/FT/FF，[四叶实际receipt](../specs/active/0341-shared-lowering-core.md#固定平衡四叶实际-codegen-receipt2026-11-11)另核7块3条件4调用/返回及左右source/flag映射，原最终verifier后原子发布；[共享inner绑定](../specs/active/0341-shared-lowering-core.md#共享条件参数的独立路径绑定2026-11-11)显式分离唯一入口flag与三个控制点来源，左右局部LoanId/Read/父边仍各自核验；[限定三叶尾续接](../specs/active/0341-shared-lowering-core.md#限定三叶真实尾续接证明2026-11-11)另证明唯一outer-false存活状态、真实merge后的单次身份令牌恢复与尾叶交接，[尾续接实际receipt](../specs/active/0341-shared-lowering-core.md#限定三叶尾续接实际receipt2026-11-11)另核实际false Goto、唯一join及单次fold，保留tail原join与最终false块的身份映射，原verifier后原子发布；[级联尾续接前端证书](../specs/active/0341-shared-lowering-core.md#限定三叶级联尾续接证明2026-11-11)另核inner-false经内外两次真实merge恢复的T/FT/FF路径，[级联实际receipt](../specs/active/0341-shared-lowering-core.md#限定三叶级联双fold实际receipt2026-11-11)进一步核两条原Goto、两次实际fold顺序及替换后的前驱，原join到最终FF块的身份保持可核验；[固定结构去重](../specs/active/0341-shared-lowering-core.md#固定路径结构去重与退出协议隔离2026-11-11)将FE与CG各自的三种有限路径结构集中，越界结构拒绝，实际producer证据与退出协议仍独立；[动态有界终止树](../specs/active/0341-shared-lowering-core.md#动态有界完整终止树合同2026-11-11)为原fixed未覆盖的深度≤3/叶≤8完整树提供独立DFS关闭token证书，并由独立有界树后端逐边核source/后代flag及实际callee/return，原verifier成功后才发布receipt；[单继续出口树](../specs/active/0341-shared-lowering-core.md#有界单继续出口树独立前端证明切片实施中)另独立证明唯一省略else出口经真实merge逐层resume至公共tail，其后端另记录原Goto链、实际相邻组件fold与tail原join到hole映射，verifier成功后发布独立receipt；前序尺寸门禁仍待审批，一般嵌套未完成。这是继续转发而非 source end，见 [forwarded 交接片](../specs/active/0341-shared-lowering-core.md#真实-source-token-的-forwarded-return-交接切片2026-11-08)。三类 raw 运输表在错误、deferred 或 typed 事实无效时一并撤销。 Shared direct ends、借用 handoff/辅助结束与 Return-prefix raw 表也由同一失败门撤销，见[原子撤销片](../specs/active/0341-shared-lowering-core.md#借用观察三表的-raw-原子撤销2026-11-10)。各片不提供完整流、全局 absence 或统一顺序；[辅助绑定独立局部八记录区域](../specs/active/0341-shared-lowering-core.md#辅助绑定独立局部区域实现2026-11-11)仅对唯一 String owner、同根双 Shared acquisition 与一次消费提供真实入场/出口/Drop 因果的局部 Complete，catalog 仍 Partial；[独立辅助 receipt](../specs/active/0341-shared-lowering-core.md#辅助绑定独立生产-receipt2026-11-11)消费该证书并在原 producer 冻结十条真实 SSA 操作，原最终 verifier 成功后才发布观察；[来源参数第二位](../specs/active/0341-shared-lowering-core.md#辅助绑定来源参数第二位2026-11-11)另显式核 aux-first/source-second 的真实发生顺序和语义身份，多根/复杂 CFG 与旧 oracle 退休仍未完成；[同步首片](../specs/active/0341-shared-lowering-core.md#真实-source-token-的同步-consumer-运输首片2026-11-08)与 [local binding 片](../specs/active/0341-shared-lowering-core.md#真实-source-token-的-local-binding-运输切片2026-11-08)分别记录 CFG、unwind 与 native 边界。
调用前缀已建立的 loan 与 borrowed temporary 随 ValueState 分支传递，保持前序 owner 活到调用结束；四项 Return-prefix 消费者（含条件返回及嵌套辅助调用）改用[固定身份 oracle](../specs/active/0341-shared-lowering-core.md#return-prefix-固定-oracle-迁移2026-11-07)，continuation 的放弃 initializer 也由真实 prefix 承接，混合 Return 分支另核 continuing binding 的固定身份与唯一 AfterStatement result endpoint，不把该结果终止当作 Return 来源结束；该输入正常继续边的辅助临时 owner 与 source handoff 已由真实 pending 身份证明。完整 absence/全流计数及正常嵌套结果的顺序 Single 边界保留；direct/prefix 同 point 的真实 call-loan 结束前序计数见[有界顺序观察](../specs/active/0341-shared-lowering-core.md#同控制点-call-loan-结束顺序观察2026-11-07)。
`LoanEndFact` 区分 CallReturn 与 ControlTransfer，同边先结束 loan 再 drop。临时 MoveOnly 枚举的 When 主体存活至完整 When 结束，臂内提前退出则在实际转移点清理。具名 MoveOnly 枚举主体有[整体判等候选](../archive/specs/1573-v1-loop-closures.md)时存活至最后一次比较，在选中或落空边析构。给临时值的字段赋值报 L0134。Unit 有界 direct declaration call 的 root/temporary、当前 owner/loan 与 frame 身份均须匹配。 后续实参提前退出时，已完成的自有 String 调用结果沿既有表发布实际结束；普通 class 工厂结果的共享实参 loan 由独立退出表记录，保留与同一临时值析构的顺序。无状态具名单例调用的实参提前退出时，该表也接收该边实际结束的普通 class 工厂或构造实参借用。同一调用可在其他边正常派发并执行原有调用返回清理。 同类调用的临时 String、Box、Rc、顺序容器与映射容器借用结束共用一张表，消费实际退出动作；Box、Rc 及映射容器的可空形式也在该合同内。括号常量分别核对已完成的原实参与内层物化 owner。 已完成的 String 字面量（含插值）可观察真实临时实参结束；内层输入清理与外层 String 分开，未完成/未访问不造 token，见[插值结束片](../specs/active/0341-shared-lowering-core.md#已完成插值-string-的直接借用结束观察2026-11-10)。Shared Field/Group 临时父字段已复用真实 token 发布结束，仅限完整 MoveOnly 父；[准入与边界](../specs/active/0341-shared-lowering-core.md#临时父字段-borrow-的真实结束事件2026-11-08)不代表完整事件流或 native 支持。 裸Int/Boolean literal的Copyable temporary Shared loan也由原pending token真实退休发布CallReturn End；不引入scalar Drop，不扩其他表达式观察域，也不单凭此开启E2直接scalar实参。
Unit `exclusive_call_prefix_ends()` 仅从实际 `EndCallLoan` 动作提取 return/break/continue 放弃 Exclusive owned 名称根调用前缀事件，保留 source-qualified call/argument/target、控制点、同点先行的普通 drop 与全部实际 `EndCallLoan` 数；该序号与 direct/borrow-prefix 口径一致，未公开 token 仍计入，不含 receiver/result/drop，见[顺序验收](../specs/active/0341-shared-lowering-core.md#exclusive-return-prefix-同点顺序2026-11-08)。不从 `end_span` 推断执行，Abort 不发布 unwind。
观测片排除正常返回、receiver、投影、provider 来源/绑定及借用结果；循环退出仅发布实际深度匹配的 token，内层跳转不结束外层前缀，失败时 raw/public 整表撤销，见[循环退出片](../specs/active/0341-shared-lowering-core.md#exclusive-调用前缀的循环退出与-raw-撤销2026-11-10)。原 Shared 查询与 Single primitive witness 保留，不授予新的求值/cleanup/native 能力。

编译单元 drop planner 按调用身份在 ValueState 保存前序借用的具名 owner，使后续实参中的
分支与嵌套调用不会提前析构它；正常 CallReturn 只解除当前调用的保护。字符串插值中的
Nothing 传播无正常出口，callable 退出时清除未提交调用的保护，避免阻止最终 owner 清理。

unit 将 Borrow temporary（含通过 typed Field/Group 链定位且与实际 Shared loan target 同源同身份的 MoveOnly 临时父字段）
及未提交的 MoveOnly Value 实参随 ValueState 分支保留。正常提交时 Value 不再清理，Borrow 在 CallReturn 逆序清理；
return 和离开调用前缀所在循环的 break/continue 先清理后建 local，再逆序清理前缀 owner，最后清理旧 local。
内层循环跳转保留外层调用 owner，Abort 不展开清理；return operand 自身不继续时也不生成
return cleanup。专用 unit native 已消费新增 pending Value operand，按这些事实清理
未提交 owner；实际 SSA/LLVM 与 native 计数证据见常量交付验收。临时 capture 收尾见 [move literal 前端事实](expected-move-literals.md)。

## 实现与测试位置

单文件实现位于 `crates/lang-frontend/src/ownership_checking/`，unit 实现位于其
`compilation_unit/` 子树。对应覆盖位于 `ownership_checking`、`ownership_structural`、
`ownership_containers`、`ownership_closures` 与 `multifile_ownership_checking` integration suites。 Unit 元素赋值复用 escaping-expression 检查，在分支局部环境退场前拒绝借用闭包存储，错误沿原赋值事务撤销事实；普通局部/字段赋值不变；元素目标按 receiver、index、RHS 顺序各检查一次，仅正常前缀执行 RHS，最后检查 owner/loan 冲突，不在 RHS 前建立元素借用。 `ownership_structural` 的未声明 component final 消费者采用同源双 Unit，保留两个 L0165 与空 call/projection；综合字段投影与显式 component 方法也复用双 Unit，保投影顺序、真实字段/调用目标、类型与诊断合同；malformed Single 类型恢复见证保留，不再经旧 ownership helper。 callable CFG/loop 的五项来源消费者使用双 Unit 的真实 source-qualified origin，保唯一来源及未知来源边界；factory 的六项返回统计/摘要消费者也使用双 Unit，保真实 Value 参数、正常 return operand 与 factory-result 来源，以及 pointer 摘要为空的边界；lambda alias/group 与递归参数转发消费者采用双 Unit，保 expression/span、真实参数身份及全表 Function 类型；另四份 CFG/loop 原源的接受性前置采用双 Unit，保各阶段 clean 与无 deferred，但不把该前置称为来源事实证明；factory/owned return 两项成功前置也经双 Unit 保 lambda/capture/函数返回类型观察，不替代摘要合同；两份原 L0138 单函数拒绝消费者以双 Unit 保各自空表，不把 loans/drops 泛化为全局错误清表；裸函数 Deferred、caller-first 原始类型及 P2 recovery/身份的 Single 见证不变。

单文件调用前缀同时保存尚未交付的 MoveOnly Value 实参义务。正常调用提交时移除义务，
不发布 CallReturn drop；return 或离开当前实参求值范围的 break/continue 发布对应
`Temporary(argument)` ControlTransfer drop，内层循环跳转保留外层待调用义务。Nothing/Abort
没有正常 cleanup。该状态与 borrowed temporary 共用既有逆序、作用域和 loop-depth 清理。

单文件常量读取直接消费 Phase 2 `ValidatedConstants` use descriptor，跳过常量声明 initializer
的运行时 flow；常量名称没有 place/root，限定读取不求值 object/companion receiver。String use
沿既有 temporary loan/drop 路径处理，二元运算的各次读取分别逆序析构。scalar/Char Value
交付和 String return 不产生常量声明 owner，closure capture 不包含常量或关联命名空间。
`OwnershipCheckedFile::constant_materializations` 发布 `ValidatedConstantMaterializations`，包含
按 expression identity 查询的 `ConstantMaterializationPlan`，区分 InlineCopy 和 StringTemporary。
计划保留 typed descriptor 的值、类型与读取身份；只记录运行时遍历到的 use，不记录 initializer
依赖或不可达尾句。typed constants 缺失、所有权诊断或 deferred 均阻止能力发布，`matches`
核对同一次 typed analysis identity。局部 initializer 保留终止流，无出口 loop 阻止后续 drop 规划。
这些行为由 `ownership_constants` 覆盖，不代表 compilation-unit 或 Phase 4 支持。

String 常量的 Group 只透传读取：Borrow loan 和 temporary drop 的 owner/value-origin 归一到
物化 descriptor 的叶表达式，call argument 与 drop point 仍保留原语法身份。通用二元左 operand、
String interpolation 及专用 String operand 的终止状态向外传播，阻止后续读取及正常 drop 规划。

String binary 的已完成左 temporary 和各插值输入进入现有 ValueState 清理栈，跨后续操作数的
return/break/continue 逆序释放，Abort 不展开。正常 binary 仍在 AfterBinaryOperands 按右左清理；
插值在 AfterExpression(外层 String) 仅清理本次输入 temporary，不释放外层结果或仍 live 的 named owner。

具体 MoveOnly Value receiver 的隐式调用没有表达式 identity；unit planner 将其作为 `This(owner)` 加入既有 pending 队列。参数提前 return 按实参、receiver 的逆序发布 drop，
正常提交移除义务，Abort 不展开。沿用既有 source-qualified receiver origin，不伪造
expression temporary。
条件 StaticSelf receiver 也进入该队列，并保留 OwnedThis 的模板类型；正常调用提交后恢复
模板析构义务，具体 MoveOnly 是否已交付由下游检查。退出时发布条件 drop，并用
`preceding_drops` 指明同一 point 中先执行的普通 drop 数量，保留后建 local、实参、receiver、
旧 local 的清理顺序；Copyable 实例不生成 receiver 析构。

function-value callee 在实参求值期间保持capture；正常CallReturn按活性清理，提前退出沿用ControlTransfer，live shared capture来源随最后closure结束后再清理。
Unit checker保留source-qualified closure来源集合及形成时的嵌套环境图；这些检查元数据不授予availability或执行能力，escape与跨Map provider检查递归到shared capture。 不可变 nullable callable alias 另存形成时冻结的 Shared 叶闭包诊断摘要，按 source-qualified 表达式与真实 symbol 身份传递到逃逸 `!!`；它不登记 holder、不延长 loan，并排除资源快照比较。作用域退出裁剪局部绑定；循环外且无捕获、无循环写入的局部 nullable 或非空 callable var 现按提交后的根赋值强更新诊断摘要，失败 RHS 沿原事务恢复。稳定语法资格、Known/Unknown 来源完整性与已冻结的危险路径集合分离：合流对完整性取交集、对危险路径取并集；Unknown 不等于安全，也不能抹去另一可达分支或混合 RHS 的确定借用证据。未知调用自身的来源、跨 callable 写入、循环和一般 nullable 生命周期仍未闭合，不授予新 loan/holder 或后端执行能力。 非逃逸 `!!` 正常完成时，提取结果继续携带操作数的冻结正见证；其后普通逃逸交付只在真实求值正常且无新增诊断后消费该结果，保留 L0131 等原错误优先级，不把诊断来源写成真实闭包持有关系。 普通字段赋值也在原真实 roots 后检查未新增诊断时消费 RHS 的冻结正见证，保持 immutable/Rc L0134 与 moved L0131 优先，不重复原 L0137，沿用原事务回滚；不扩展字段存储的后端能力。 成功形成的非循环 move lambda 另按真实 Owned capture SymbolId 冻结形成前正诊断见证，保留到 lambda 结果以检查外层逃逸；仅非空发布，不写真实 capture graph 或 Known，也不授予跨 callable 资源能力。 普通非跨线程 Value 参数完成求值后，在原 roots 拒绝未发诊断时消费同一 operand 的冻结正见证，再决定是否 apply contract；SharedLoan、跨线程和错误优先级不变。 捕获检查成功后，非循环、Owned、不可变局部 Val 的非空形成前诊断见证可按同 symbol 传入 body 诊断绑定，供真实 Value 消费者检查；不复制 Known、mutable 资格、holder 或 loan，Shared/mutable 捕获来源仍另行闭合。 普通构造存储在参数正常求值且原 roots 检查未新增诊断时消费同一实参的冻结正见证，拒绝后不发布该 delivery 或完整构造计划；原源码求值顺序与终止参数计划不变，不新增构造类型准入。 Map 下标存储与 put 的 Value 逃逸边界一致：原 receiver/key/value 求值和 mutable/Mutation 权限检查成功后，消费 value 的真实 roots 与冻结正见证；保 L0134/L0131/L0135 及提前退出优先级，不改变持有或 loan 释放。 循环外 callable var 的诊断来源另以懒分配私有 shadow 保存：实际无 next/continue 回边的 while/loop 只对成功的 null/透明 Group(null) 写入形成空值证明，合入零轮与 break 路径后才投影；Unknown 写入、未证明回边与循环内消费不获新 shadow 资格。普通 for 不借用该 no-backedge 凭据；现有已授权 List 的 0/1 精确形只选择真实零轮或单轮出口上的 mutable 诊断见证，提前 break/continue 绕过清空仍保留可能来源。真实 holder/loan 不变。
If/When保存实际尾值来源，交接已移动且不再活跃的局部根；释放按活跃根递归，防原binding或重绑定污染快照，并保留已求值callee与replacement保护。
`map_closure_lifetime_matrix`核同次capture/ASAP事实，原Unit Resource/Pure邻控独立保持；这些前端事实不表示带capture的Map循环已进入native范围。[Unit owner capture 候选](unit-owner-transport.md#capture-formation)另记形成身份观察。 `ownership_map_with` 的泛型callback与loan消费者现仅用双入口Unit，保留原源码和loan数量下界，不代表新的结束事件或native证明。 `ownership_closures/capture_identity_unit` 的双 Unit 入口保留 Resource 捕获顺序、Copy/Move/Transferability、capture/named drop 责任及 nested/shadowing 原见证；不证明动态 Choice/循环传输，不替代其他 Single 生命周期见证。 对跨循环边新保存的 Shared MoveOnly owned-source 环境，Unit 现以 L0164 拒绝未证明运输；已建立环境、body-local、Borrow/Inout、无捕获/Copyable及可独立证明零轮路径保留；保留的共享捕获若经回边存活，会与循环内的写入、独占借用逐一核对（`loop_carried_capture.rs`），仍被持有时报 L0135，入口闭包来源未知时报 L0164，`break` 出口同时带上后续轮次的新环境，条件 owner/phi 和下游执行仍未完成。

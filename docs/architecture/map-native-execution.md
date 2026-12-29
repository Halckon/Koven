# Map 原生执行当前边界

> **性质**：当前实现事实 · **状态**：current · **读取时机**：修改 Map 的类型、所有权、SSA 或 LLVM 时 · **唯一真源**：代码与测试；交付账本见 [SPEC0288](../archive/specs/0288-map-native-execution.md)

Map 的实现按具体 K/V 实例建立布局，不以 `Map<String, Int>` 特例承载其他类型。
单文件与编译单元都消费 typed Map 描述符。签名及表达式入口均检查键的 Hashable 能力和
值的结构化存储约束。查询结果对可空 V 保持归一化。[八种整数](../archive/specs/0863-integer-map-keys.md)与[已支持的结构值类](../archive/specs/0865-structural-map-keys.md)到达同一查找和写入路径。 [非泛型外层的闭合泛型字段键](../archive/specs/0847-composed-generic-value-map-key.md)沿同一字段布局及哈希路径。 可空键先哈希存在位，只在非空边读取载荷；String 与顺序容器用空数据指针表示 null，其余类型用独立标志字段。`Unit` 键哈希为常数且恒等，槽位按零大小存储。结构键逐字段、逐活动载荷递归，同样适用于嵌套的可空字段（[SPEC-1388](../archive/specs/1388-v1-hashable-map-keys.md)）。

## 所有权与 SSA
`contains`、`get`、`requireValue`、`withValue`、`remove` 按 Borrow 使用键；`put` 和下标赋值按 Value 交付键和值。
交付只退休 MoveOnly 的源 binding，Copyable 标量与 value class binding 仍可复用。
变异要求 mutable receiver 的 Inout 权限；普通调用事实和下标赋值遍历都执行检查。
SSA 的查询键是 Value 或 active Shared Loan，exclusive/失效 loan 被 verifier 拒绝。
`MapPut` 消费旧 owner、键和值，产生更新后的 owner；`MapRemove` 消费旧 owner，
产生更新后的 owner 和 owned nullable 结果。双分量借用遍历见[有限支持矩阵](map-borrowed-iteration.md)。for owner 运输见[Map loop owner](map-loop-owner-carry.md)；调用前缀/return 清理见[Map调用前缀](map-call-prefixes.md)。

资源类型规划递归检查 Map 的 K/V，登记元素 drop glue。LLVM Map drop 遍历 Occupied 槽位，
分别析构 MoveOnly 键和值，再释放 buffer。覆盖先析构旧键和值，再存入新条目。
删除析构旧键并交付原值；原值由结果 owner 的清理事实负责，Map 不再析构它。

单文件与 compilation-unit 的普通短路清理按 RHS 求值出口与跳过出口分别规划，并在 SSA 合流前消费对应 drop 事实，
避免 Map 最后一次查询只在 RHS 路径释放而导致合流缺少 binding。

Copyable 非 nullable V 的查询/删除使用 Module 登记的 `{Boolean presence, V payload}` aggregate；
verifier 核对 presence、payload 所有权与注册身份，拒绝裸 V、未登记同形 aggregate 和 MoveOnly 复制。
缺失返回 false 与零初始化 payload；已存 0/false 保持 true。[浮点 Map 结果](../archive/specs/0869-floating-container-storage.md)在双命中边执行 IEEE 比较。null 比较读取 presence，等值比较同时
检查 presence 和值；窄化与 `!!` 受检 Copy 提取，缺失才 Abort。编译单元签名先登记可达的结果类型。[`?:`](../archive/specs/0760-copyable-map-lookup-elvis.md) 可直接消费已登记的标量 Map 结果。已有 Copyable 布局的 [整数 Range](../archive/specs/0843-map-range-elvis.md)、[值类与枚举](../archive/specs/0845-map-nominal-elvis.md)走同一合流，均只在缺项分支求值右侧。
两入口的 Copyable 窄化 Borrow 实参核对 typed non-null 的 source/root、声明/窄化类型、注册 payload 和
Copyable 后复制 inner，建立短时 shared place/loan，保留原 nullable binding，不重解释 aggregate。
不扩大 MoveOnly 提取、普通 inline nullable ABI 或 entry 借用。查询结束清理 receiver/key；前序 owner 的控制转移义务不变。receiver 或 key 是临时对象的字段时，前端把父对象登记在同一查询完成点；receiver 是容器元素时只借用该元素（[SPEC-1563](../archive/specs/1563-v1-place-and-temporary-operands.md)）。

枚举、值类、String 与顺序容器等 MoveOnly inline V 的 owned remove 交付[普通内联可空值](../archive/specs/1560-v1-single-nullable-layout.md)；普通布局
不登记的 V 仍用登记的 presence/payload aggregate。结果所有权与 V 一致，条件 drop 只在 present 分支析构 payload，缺失的零值不承担 owner。
`!!` 复用 NullableBranch 的真实 owner/proof 关系和 NullableTake 的消费，缺失边直接 Abort。
payload view 使用入口栈槽，不产生隐式 Box；verifier 封闭普通 aggregate explode、
field/place/loan 对 owned 结果的绕过。Resource class 仍使用现行 pointer-niche nullable ABI，
删除结果保持 lexical 生命周期，并到达原隐藏 deinit。单文件只允许 typed Map 描述符
已登记的 nullable 结果绕过普通 Resource 包装拒绝，未启用无 Map 的 Resource? 参数。两条 drop planner 与活跃性路径
按 typed Map put 描述符消费下标赋值的 K/V，并保护 receiver 和已求值参数至交付点。非消费 Borrow、owner/proof与storage首片见[owned Map结果借用](map-owned-result-borrow.md)。

## requireValue 的真实 receiver 与槽位借用

single/unit 的 typed `requireValue` 描述符保留实际 receiver、key、K/V 和唯一 receiver
返回来源；结果 target 是 V 本身，nullable V 不再包装一层 nullable。它与普通函数共用
结果绑定、caller source continuation 及 scope-end 事实。unit Shared receiver 对该调用
另发布真实 place 的 LoanFact，后端据实际 call/argument identity 建立来源 loan。
key loan 在同步查询后结束，receiver loan 延续到结果作用域退出；借用期间 put/remove
或移动 Map 报 L0135，普通 owned 绑定报 L0163。结果先结束，来源随后结束，再恢复变异
或 owned 交付权限。普通 receiver/Inout 返回形状没有因此开放。

`MapRequireValue` 输入 active Shared Map loan 和只读键，输出 Shared V loan；类型合同
不要求 V Copyable。alias roots 与 parent-child 检查将真实 slot 依赖连接到 receiver，
verifier 拒绝 owned 结果、错误来源 target 和活跃子 loan 前的来源终止。
LLVM 的 contains/get/requireValue 共用有界 lookup，得到 Occupied 条目的实际 slot 地址；
requireValue 在 found 分支返回 V 字段地址，不读取、复制、移动或 retain V。Missing
走既定 Abort；present-null 的 nullable payload 仍返回非空的槽位位置借用。

正常 single/unit native 覆盖 String、含 String 的 MoveOnly value class、Resource、现行
pointer-like nullable V 的 present-null/present-value；各 scope 后恢复 Map 变异，Resource
覆盖和最终清理到达原 deinit。独立 missing 源码执行正常 Abort 路径。readonly Map 参数
的 receiver 合同及普通 borrowed wrapper 另有前端/SSA 正例；非空 readonly Map 的 native
命中场景未单独验证。旧 get/remove 的 nullable V 边界保持。

## withValue 的作用域访问

single/unit 的 typed 描述符保留 receiver/key/action 与通用 K/V。参数和 receiver 使用
真实 Borrow 所有权事实；unit 共享 capture 对 exclusive receiver loan 保持只读限制。
`MapWithValue` 同步操作的 verifier 要求 active Shared Map/key/action 和唯一 Borrow V
→ Unit callable signature。LLVM found 分支取得 Occupied slot 的 V 字段地址，交给现有
closure ABI 调用一次并返回 true；missing 返回 false。没有 V owner、copy、move 或
retain，也没有 caller 条件借用结果。Borrow 参数非逃逸使用现有 frontend 检查。
参数清理复用 pending call 事实，unit 以稳定 pending slots 跟随 CFG loans；callback 后
结束实际建立的输入 loans，再消费参数临时值与 CallReturn drops；临时 key/action owner
在其 loan 结束后析构。独立输入 loan 的相对结束次序不作为语义要求。

unit callable planner 将实际 action LoanFact 对应的封闭来源登记到既有同步 callback
路由表，Resource lambda 使用同一来源登记与 deinit 规划，不再被未登记保护提前拒绝。
Borrow callback 参数布局复用现行通用 storage mapper。callback 正常 return 消费既有
清理事实；既定 Abort 保留已求值前缀的非展开终止，不以活跃临时值误判失败。

正常 single/unit native 已证明 String、含 String 的 MoveOnly inline、Resource、共享
capture、Missing 不调用、callback 局部 return 与之后 Map 变异；nullable V 的实际
`item == null` 分支区分 Missing、Found(null)、Found(value)，没有改写为固定输出。
空 readonly Map 的独立 Missing 路径同样执行。正常逐指针 malloc/free 计数覆盖临时
String key、共享 capture 和 Resource 清理，每个 owner 精确释放一次。纯 SSA 合同测试
查询未改写的正常产物，检查实际 V-slot/callback signature、输入 loan 终止及临时 owner
清理；负例只查询错误类型/交付合同，不生成或运行故障 IR。

前端所有权负例的源码先通过 single/unit parser/type，分别拒绝 callback 内 put/remove、
owned 交付 Map/value、字段存储、move capture 和共享 closure 的 owned 逃逸，诊断保留
实际 Span。`return value` 另由 callback 的 Unit 结果合同产生 L0087，不把该类型拒绝
冒充所有权拒绝。新增 last-use 的接线见 SPEC0288 §2.10，前一冻结片双 crate 全库见 §2.11；本轮 alias/promotion 见 §2.12。

## 普通借用返回与 caller continuation

Guide v0.42 的普通结果在 parser/type 层保留声明模式与唯一 `from`。Phase 3 的
`BorrowReturnOriginFact` 由 single/unit 的实际返回交付点发布：稳定参数、只读字段投影、
generic/nullable 对象及 typed 命名实参映射的普通包装返回。错误来源报 L0162，owned
绑定/返回/实参交付即使 Copyable 也报 L0163，primary 和来源 label 保留真实 Span。

`BorrowResultFacts` 另保存显式结果绑定 identity、调用方真实来源 lease、父结果绑定和
原来源调用 loan 的 call/argument identity。成功返回只结束无关实参 loan，来源 loan
交接给结果；普通包装返回交付原来源 loan，不能在内部 CallReturn 结束。建立绑定前
须找到实际 Shared active loan 并完成交接，命名实参按原 LoanFact 的 begin Span 匹配。
callee 的 payload 投影仍由 actual-return origin 描述，来源 lease 不能冒充 payload 地址。

词法 scope-end 基线中，stable place 和只读 alias/reborrow 不取得 owner；来源 owner
受独立保护，不按 owned ASAP 结束 loan。initializer 前缀仅保护来源，正常完成后才建立
结果；提前 return 清理原调用前缀，不发布未建立结果的 end。scope/return 边先结束子结果，
再解除来源/父依赖，最后清理 owner；同点的 `BorrowBindingEndFact` 在 drop facts 前消费。
借用绑定和调用结果不生成 payload owner/drop，父结果在子 scope 退出后继续有效。
single/unit 使用各自封闭 ID，诊断或 deferred 时原子清空新结果事实。

具名DirectCall同步Borrow实参已接通，事实与清理见[同步Borrow实参](synchronous-borrow-result-arguments.md)。
outer结果继续绑定/转发、控制initializer、closure、循环及receiver/Inout来源等仍保持未支持边界。

直线局部序列另使用独立的未来使用证明，不复用 owned ASAP liveness。证明按真实 name
symbol 收集剩余表达式中的访问，并沿 binding 的实际 parent 链保留全部存活祖先；多个
独立结果分别保留来源 lease。只有完整可遍历、含本层 borrow val 声明的序列才提前结束
本层绑定，继承的外层绑定保持词法存活。nested block、return、条件求值、closure、cast
及循环等不在该证明内，整个序列保守保留 scope/return 处理。正常语句完成后发布
AfterStatement 的真实 end facts，checker 同步撤销该结果 continuation；drop planner
按子到父顺序发布 ends，再按原 owned/Resource 规则决定来源清理。新 native 矩阵证明
same-scope owned 交付、Map 覆盖权限恢复和 Resource 词法析构顺序，见 SPEC0288 §2.10。

后端已接通无 receiver、唯一 Borrow 来源及其余 Borrow/Value 形参的表达式返回、直接具名包装调用和具体泛型实例；Value 映射、唯一消费及 concrete drop 特化见 [SPEC-0306](../archive/specs/0306-mixed-value-borrow-result.md)，结果 pointer ABI 不变。
唯一来源可位于任意参数下标；来源与结果分别
保存 semantic target，返回字段允许与来源根对象类型不同。函数签名记录
唯一参数来源；`BorrowCall` 产生 shared 子 loan，`BorrowReturn` 交接指定入口来源链。
verifier 对齐参数、target 与结果 delivery，校验 active source、storage alias、父子依赖和
终止次序。lowering 消费实际 origin/source/end facts，借用读取使用真实返回 loan，含透明
Group；词法及已证明的 last-use 终止先结束结果，再结束本调用实际建立的来源 loan，
然后消费 owner drop。调用派生的子结果复用实际父 loan，父不得在子结束前终止；
直接引用已存活 borrow parent 的 alias 验证真实 parent/origin/name/semantic target 后生成独立
SharedReborrow，复用父的实际 payload pointer，消费既有 ends；多个 alias 与调用子 loan
都先于父/source 结束，之后恢复 owner 交付与 Map 变异权限。owned root/字段直接 initializer
没有 parent，仍在 SSA 前带 Span 拒绝。
LLVM 返回指向原 target storage 的非 owning pointer，不制造 owner、copy 或隐藏 RC；callee
不析构来源。返回投影逐层匹配 actual origin 的字段 symbol 与实际根参数，再复用
SharedFieldLoan/SharedHeapFieldLoan；verifier 检查真实布局 target 和唯一来源链。
single/unit 的 String、Int、含 String 的 MoveOnly value class、Resource、inline/heap 字段
和现行 pointer-like nullable storage 已有正常 object/link/run。null payload 仍具有存储位置
的 shared loan；LLVM 身份返回直接返回入口 storage pointer，包装不读取或 unwrap payload。
Resource 源在借用 scope 后仍可 owned 交付，并且原 deinit 只执行一次。纯 verifier 合同
负例只查询正常源码产物，不改写 IR 或注入动态故障。

owned root/字段直接 initializer 已消费真实 origin/parent/projection 与结束事实，创建 root
及字段 loan 并保存新祖先，按叶到根清理；parent 的实际 payload 与 canonical source lease
分别验证，不能由 lease 猜测字段地址。single/unit 五组正常 native 与精确清理回归通过。
Inout 参数、索引投影、block 返回和 caller CFG 运输仍以实际 Span 结构化拒绝。类型能力受现有 storage mapper 限制，未启用通用 inline nullable 或新的
Resource wrapper。现行 pointer-like nullable 的 owned null 比较复用 NullableIsNull；Borrow 参数的 null 比较
使用 NullableLoanIsNull，verifier 要求 active Shared nullable storage loan，LLVM 仅加载
该 storage 的 pointer bits 并比较 null，不创建 payload owner、复制、retain 或 unwrap。
该接线只处理已发布 NullComparisonDescriptor 的存在性比较，不开放借用 payload 的通用
窄化 view 或 `!!`。实际三态 callback native 和原 unit 比较源码均有回归；验收状态见
[SPEC0288](../archive/specs/0288-map-native-execution.md)。

多参数的实参映射、来源分流、验收与保留边界见[普通多参数借用](multi-parameter-borrow-results.md)。
## 哈希表与执行证据

Map/MutableMap header 为 `{buffer, size, capacity, tombstones, first, last}`；槽位为 `{state, K, V, prev, next}`，状态仍为 Empty/Occupied/Deleted。
八种整数、Boolean、Char 按标量哈希，String 按 UTF-8 字节哈希和比较。[整数 Range](../archive/specs/0868-integer-range-map-keys.md) 及结构键中的 Range 字段按升序序列匹配，同型空区间共用哈希值。[Copyable 枚举键](../archive/specs/0821-copyable-enum-map-keys.md)先区分标签，再递归处理活动载荷；零字节载荷无访存。[含 String 的非泛型枚举键](../archive/specs/0823-string-enum-map-keys.md)复用已有 String 哈希、键借用与槽位析构。[含结构值类的 MoveOnly 枚举键](../archive/specs/0827-move-only-enum-value-map-keys.md)对活动载荷沿同一类型递归校验和哈希路径执行。[含值类的 Copyable 枚举键](../archive/specs/0829-copyable-enum-inline-value-map-keys.md)接纳现有内联布局中可哈希的标量或 Range 叶。 [SPEC-0833](../archive/specs/0833-value-class-enum-map-keys.md) 允许值类键含非泛型 Copyable 枚举字段，按标签及已有标量载荷作结构比较。
初始容量 16，按 size+tombstones 的 75% 阈值扩容并移动条目；删除增加墓碑计数，复用减少计数，rehash 清零。
探查最多扫描 capacity 个槽位，记录首个墓碑；整表都是墓碑时也能复用并终止。

正常 native 回归覆盖 String 键和值、Resource 覆盖及作用域析构、owner 删除结果、碰撞与
墓碑复用、整表墓碑连续增删、扩容，以及 Boolean/Char 查询。Char 使用已支持的 const
物化入口；这些证据不扩大普通 Char literal 的 lowering 边界。
正常 malloc/free 计数逐指针核对释放；多文件 Map<String, Resource> 验证正逆输入顺序的
确定 SSA、跨文件构造、覆写、键借用复用与两次用户 deinit。
## 编号场景与保留边界
这是代表场景，不是全组合。provider 是真实迭代源，“无”表示无迭代；Map 的 owned/Borrow/Inout、Resource 分类与 K/V 的 Copyable/MoveOnly 分列，payload 可复制不等于 Map owner 可复制。
“正例”限所引源码及证据层；“拒绝”有测试断言；“未评估”不推定成功或语言禁止。细节与未选后继沿原专页追溯，不在此批准或排期。
| 场景 | 入口 / 操作与退出 / provider | Map / K、V及结果 | 证据与边界导航 |
|---|---|---|---|
| M01 | single / put、get、remove / 无 | owned、变异Inout / 标量或String键；Copyable V | native正例：T1；各K/V非全组合，Char限const |
| M02 | single/unit / key return各分支 / 无 | owned或Borrow / String→Int；Resource V限owned contains/remove | native正例：T2；临时receiver限get/contains；[调用前缀](map-call-prefixes.md) |
| M03 | single/unit / put key/value return / 无 | owned、Inout / 依fixture | native正例：T1；其他退出未评估，边界同M02 |
| M04 | single/unit / for正常耗尽 / Array（两入口）；List/MutableList（single） | 非Resource owned / String、MoveOnly V | native正例：T3；unit独立对照；[loop owner](map-loop-owner-carry.md) |
| M05 | single / 混合/多/无条件 return/continue、无条件或多 break、扩展 seed / Array；另测 RangeView | 非 Resource owned；Int→String | 拒绝：T4/T10/T11；条件 break/continue/return 单列 M14/M15/M16/M17；后继同 M04 |
| M06 | single / Resource分类对照 / Array | Resource Map / Resource V | SSA/LLVM正例：T4；更广退出native未评估；后继同M04 |
| M07 | single/unit / remove后窄化、Borrow、!! / 无 | Map Inout；独立结果owner / String、MoveOnly、Resource V | native正例：T5；single重入不外推unit；[结果借用](map-owned-result-borrow.md) |
| M08 | unit / M07结果Borrow返回、key内嵌调用、下标 / 无 | 独立结果owner，不是entry loan | 拒绝：T6；0299后继仍开放，0307不自动关闭 |
| M09 | single/unit / requireValue、withValue 命中或缺失 / 无 | Shared receiver/slot / MoveOnly、Resource、可空句柄和可空标量 | 既有 native：T7、[只读 Map String](../archive/specs/0291-readonly-map-construction.md)。可空标量与缺键的独立三态见 [SPEC-0870](../archive/specs/0870-nullable-scalar-map-values.md) |
| M10 | single/unit / nullable旧查询、remove / 无 | get的Copyable nullable或MoveOnly V；remove的nullable V | 拒绝：T8；L0130/L0136或UnsupportedNode/Span；后继未选，不开放owned三态 |
| M11 | single/unit / put T→T?、覆盖/null / 无 | owned、Inout / 可空句柄和可空标量 | T7 覆盖可空句柄。SPEC-0870 中 Map 条目占用与标量存在标记各自独立 |
| M12 | single/unit / 缓存结果后再建 Map / 无 | Int?、String?、MoveOnly Packet? 槽位 | T9 核对 Int? 复用查询布局，以及 String? 和 MoveOnly Packet? 槽位的原拒绝 |
| M13 | unit：`value.n`/`value.text`；single：`value.number()` / 无 | M07独立结果的inline Borrow callee | unit普通Borrow参数[直接字段](direct-field-replace.md#普通-borrow-inline-参数字段)已由0309有界接通；single非泛型普通Borrow方法由[0316](../archive/specs/0316-single-readonly-value-methods.md)接通，原0299方法源码的两入口普通native对照通过；不外推全部M07组合，显式clone正例独立 |
| M14 | single / 有界条件 break，loop 后 live/dead / Array、List、MutableList | 非 Resource owned；String/MoveOnly V，构造/own seed | SSA/native 正例：T10；unit basic/constant live 既有成功、dead 拒绝独立对照；[loop owner](map-loop-owner-carry.md) |
| M15 | single / 一个条件 continue+fallthrough / Array、List、MutableList 的 temporary/Borrow source | 非 Resource owned；String/MoveOnly V，构造/own seed | SSA/native 正例：T11；unit四格基线已有成功；owned local source 已由0312独立证明并验收原fixture及双Map四格，边界见 [loop owner](map-loop-owner-carry.md#owned-source-的独立证明) |
| M16 | single / 一个条件return+fallthrough / Array、List、MutableList temporary/Borrow/local/own | 非Resource owned；String/MoveOnly V；Unit/Copyable或独立owned返回 | SSA/native正例：T12；owned source由[0314](../archive/specs/0314-owned-source-conditional-return.md)独立证明并验收；unit24格单列，外围Resource与更广operand边界见[loop owner](map-loop-owner-carry.md#条件-return-的独立终止路径) |
| M17 | single / 单条件return operand最后remove/contains / temporary Array<Int> | 单个非Resource owned Map<Int,String>；owned Int返回 | SSA/native正例：T13；unit basic/constant基线已有成功；0/1/3、first/last/never、present/missing为代表格；严格提前清理范围见[loop owner](map-loop-owner-carry.md#return-operand-最后使用的提前清理) |
测试位于 [`lang-codegen/src`](../../crates/lang-codegen/src/)；下列为其相对路径，T8前端例外明确列出。T1 `native_map_tests.rs`；T2 `native/unit_map_key_return_tests.rs`；T3 `native/unit_map_loop_owner_tests.rs`；T4 `ssa/lower_frontend_map_loop_tests.rs`。T5 `native/unit_owned_map_borrow_tests.rs`；T6 `ssa/owned_map_borrow_boundary_tests.rs`；T7 `native_borrow_result_tests.rs` / `native/unit_borrow_result_tests.rs`。
T8 [`frontend/type_map.rs`](../../crates/lang-frontend/tests/type_map.rs)、`ssa/lower_frontend_map_tests.rs` / `ssa/unit_map_tests.rs`；T9 `ssa/map_promotion_contract_tests.rs`。
T10 `ssa/lower_frontend_map_break_tests.rs` / `ssa/lower_frontend_map_break_structure_tests.rs` / `native/unit_map_break_tests.rs`。
T11 `ssa/lower_frontend_map_continue_tests.rs` / `ssa/lower_frontend_map_continue_structure_tests.rs` / `ssa/lower_frontend_map_continue_source_tests.rs` / `native/unit_map_continue_tests.rs`；local/派生loan专例只含SSA/LLVM，native矩阵不冒充该专例执行。
T12 `ssa/lower_frontend_map_return_tests.rs` / `ssa/lower_frontend_map_return_structure_tests.rs` / `ssa/lower_frontend_map_return_controls_tests.rs` / `ssa/lower_frontend_map_return_matrix_tests.rs` / `native/unit_map_return_tests.rs`。T13 `ssa/lower_frontend_map_operand_last_use_tests.rs` / `ssa/lower_frontend_map_operand_structure_tests.rs` / `native/unit_map_operand_last_use_tests.rs`。
M13字段证据见 `ssa/borrow_value_field_tests.rs`、`native_borrow_result_tests.rs` / `native/unit_borrow_result_tests.rs`；single方法/原0299组合证据见 `ssa/single_readonly_method_tests.rs`，receiver来源边界见[只读方法接入](receiver-borrows.md#single-普通-borrow-value-class-方法)，不外推全部[结果借用](map-owned-result-borrow.md)组合支持。
复杂CFG/NLL仍保留L0164，未接通ABI在SSA前拒绝；条件借用未批准。可空槽位使用 NullableHandle 或已支持的可空标量表示。历史 0288 §2.12/§2.13 记录原验证范围。
Linux Map ASan/LSan曾在PR69 run `37946407889`闭合G5；macOS仅正常计数，不宣称动态检出；[历史验收](../archive/specs/0288-map-native-execution.md#71-g5-远端证据2026-10-09)。

# 普通多参数借用返回

> **性质**：当前实现事实 · **状态**：current · **读取时机**：修改多参数普通Borrow结果时 · **唯一真源**：lang-codegen源码与正常source测试

多参数调用按源码顺序求值、typed argument mapping 排列 ABI 参数，来源再与真实
BorrowSourceLoan 的 argument identity 对齐。unit call frame 保留每实参新建 loan 的 pending
槽位来源，只有来源组延续到结果；不能把 loans_ending_at 的全部枚举当成非来源终止事实。
两入口先结束全部无关新建 loan，再消费 AfterExpression/CallReturn drop；同 owner 多次
Borrow 不合并实参身份，复用入口或外部 borrow val loan 不会由内部调用结束。BorrowCall verifier检查所有
Loan operands的活性，结果alias与依赖仍只连接唯一source。16组普通源码已通过两入口
SSA/原版LLVM及object/link/run，覆盖来源首/中/末、命名反排、同root/不同root、wrapper、
Resource临时与字段、Copyable和MoveOnly泛型；有界账本见
[SPEC-0305](../archive/specs/0305-multi-parameter-borrow-result.md)。

普通借用包装调用的实参不接通CFG运输：除原控制流门外，实参子树中的checked负号和
非空断言明确拒绝，并核对实参lowering未新增caller block。辅助实参的即时range producer、
具体callable storage仍留后继；已有稳定View metadata不随之禁用。此片不改变LLVM ABI，
不证明完整M2B、receiver/Inout来源、复杂CFG或完整NLL。

实现入口是两套`borrow_result.rs`、unit `call.rs`、`verify_borrow_result.rs`与
`verify_ownership/borrow_result.rs`。模型的BorrowCall/source与BorrowReturn身份保持，
LLVM adapter继续使用既有多个Loan pointer参数和单一storage pointer结果。

语言合同见[Guide10](../guide/10-ownership-borrowing-drop.md#普通借用结果与显式局部绑定)，
本片不修改现行语义或ADR。普通结果的基础storage及词法/last-use规则见
[原实现快照](map-native-execution.md#普通借用返回与-caller-continuation)。

`type_borrow_result` 三项原签名与实参映射测试使用 MemoryDocument/Rooted 双入口，
保留可空/inout/this 来源正例、L0162 拒绝以及 Parameter(1)/named argument 映射断言。
这些 raw 类型事实不额外授予 ownership 或 native 能力。
`ownership_borrow_result` 的四项原消费者也覆盖双入口：wrapper/local scope 恢复、实际
foreign/temporary 来源拒绝、借用存活期间禁止 source move，以及普通 val 不隐式拥有借用结果。
`ownership_borrow_origins` 五项消费者在双入口保留 direct/projected/nullable/wrapper 的
实际来源数量、未证明路径与错误交付的原子拒绝、精确 primary/来源 label 断言。
`ownership_borrow_last_use` 全八项原测试覆盖双入口，保留父子逆序/独立结果的精确
source-qualified endpoint、未来使用/Map失效冲突、call-return 边界与保守 scope endpoint。
普通 Unit 的直线、无继承借用 scope 只索引本次新发布的 binding 行，并逐一核对当前活跃
symbol 的实际位置；缺失、缩短或不匹配时仍用原查询。结束顺序仍从原发布次序反向读取，
不会用 symbol 排序代替 child → parent。8/16 个真实普通函数的该阶段行访问从 536/2096
降为 80/160；这是 last-use 查询工作量，不是编译耗时。借用期间的失败赋值仍不发布计划。
`ownership_borrow_continuation` 的 capture/conditional/nested-call/temporary/loop 五项拒绝
消费者也覆盖双入口，错误时 bindings/ends 不发布；独立 Single loan-end witnesses 保留。

普通直接调用的 Unit loan-end 覆盖 Owned-return 根实参、普通 String 和经同轮构造事实
确认的完整 MoveOnly temporary。构造实参须匹配实际 Shared token 和 owner，普通工厂
调用结果沿用原边界。后续 ownership 错误或 deferred 撤销事件能力。借用返回来源交接
仍由其独立事实和 Single loan-end 见证覆盖。

`borrow_call_handoffs()` 额外发布直接 borrow-return initializer 到显式 borrow val 的
有界正常返回观察：真实 pending source token 捕获后，只在 binding 正常提交时发布，
保留 source-qualified loan/binding/CallReturn 身份。首片无 receiver/parent，来源限当前
存活的 formed-owned 根，实际 loan tokens 限 Shared 根；Value 辅助参数并未整体排除。
错误/deferred 会撤销该能力；不提供辅助 loan 结束或完整 cleanup 流，旧 Single 对照保留。
其余五项普通 Unit continuation 消费者也覆盖双入口：nested/alias 权限恢复、live-result
冲突、scope/return 父子清理、真实诊断 span 与 nullable/generic/copyable binding；
三项依赖独立 loan-end stream 的 Single 对照仍完整保留，其 Unit 半部同样覆盖两入口，
并校验 source/key 身份；parser-only 拒绝不变，Unit 仍未发布独立 loan-end stream。

`ownership_nested_borrow_arguments` 的 direct/grouped、named/mixed/multiple-chain 与
generic/field/wrapper/parent 三项成功消费者覆盖双入口，保留独立 Single loan-end
及逐项 call-use 合同；另外两项精确顺序/owner-drop 成功 witness 也覆盖双入口，
保持 grouped/named 身份、parent 存活与 owner 在 outer-call-return 唯一 drop 的断言。

`borrow_call_prefix_ends()` 从实际 Return unwind 的 EndCallLoan 动作发布借用来源结束
切片；ValueState 记录真正进入的 direct initializer 与候选source argument身份，实际
unwind时核已求值token、原operand place、仍存活Shared owned根并记录action下标。
因此不再要求最终binding证明，可覆盖无正常出口的直接initializer，但不表示结果建立；
正常handoff、结果终止和完整cleanup流不能互相替代，原Single对照继续保留。
跨文件提前 return 样本在 provider/caller 输入重排下核对 caller 的 call/argument/return/
owned root 身份与 provider 的参数 Span；两条兄弟 return 边分别保留实际来源 token 和
唯一 owner drop，精确核 preceding_drops 为零。它们是静态边的独立证据，不表示两边
在一次运行中同时执行，也不把该切片升级为完整 cleanup 流。
嵌套辅助调用提前 return 的固定源码样本同时核来源 prefix 与普通 direct-call 两类
实际 token；两者均在同点 drop 前结束，随后按 temporary、owned root 的精确顺序清理。
两类切片不能给出彼此之间的统一事件序，测试保留两条 Single 结束见证。

Refine 支持普通调用者中已证明不能分派的借用结果调用前缀。typed 无正常继续、owned
不分派及实际调用计划的空 dispatch key 共同准入。已完成实参保留原 loan，退出先结束
这些 loan，再执行原析构。未完成的 `borrow val` 不建立绑定或结果 loan。

普通局部 `borrow val` 的 Copyable 值实参中，显式 `if` 的一臂可直接执行无值
`return`，另一臂可继续分派。准入要求正常路径的绑定事实和该 Return 上属于同一
调用、来源实参与来源目标的 prefix end。退出臂结束来源 loan 后析构，正常臂保留
来源 loan 并建立结果绑定。来源实参在退出实参之后求值时缺少该证明，沿用原准入
结果。同一函数的其他普通绑定只有经词法顺序证明在该 initializer 前已结束或后才
建立时，才复用该 initializer 的退出证明。证明按 source-qualified initializer 索引，
越过分支或 lambda 时不传递。双正常臂的实参 CFG、外层借用或 carrier 返回及
循环内普通借用绑定沿用各自门禁。

Unit 的直接根别名由已验证的绑定事实匹配同源、同类型的普通名称。已形成的 owned
local 和 Owned/Shared 参数走到达的别名 lowering，按实际结束点处理 loan，再由 SSA
verifier 检查跨块存活。直接子别名须匹配同源同类型的真实父绑定和同一根。
符合 subset 的普通 Borrow 参数父子链由 Refine 消费，Map/MutableMap 保留对应兼容路由。
借用返回调用、投影、carrier 与 Inout 根分别由各自入口处理。

已授权的 Range 生产者所在源允许一个精确的标量尾返回：具名普通借用绑定源自该函数
形成的 List 根，受权原语构造的 Range 交付给同步 Borrow 消费者并返回它的 Int 结果。
普通 Unit 以同轮调用、来源 loan 和实际 Return 结束事实核对该尾部；SSA 先结束
metadata 和 Range，再结束原返回借用与来源，最后释放 List 并返回原标量。此路径不启用
封闭 Range 试验，不开放应用直接调用原语，也不覆盖其它根、额外活跃绑定或后续实参跳转。
普通应用调用真实标准库 `take(alias, 2)` 也走这条固定尾返回：只接受具有同一声明
`from` 与唯一实际返回见证的已验证生产者，见证根须是该生产者的第一个形参；调用方的
实际来源与退出结束事实另核对。两种 Rooted 源顺序均原生返回 37 并只释放原 List 一次，
计算 count 仍拒绝。

# Unit 退役账本：借用交接证据

> **性质**：本地测试证据，非规范 · **状态**：current · **读取时机**：复核 E2 借用结果、Range、提前退出及逃逸用例时 · **唯一真源**：原源码、定向测试与逐条注明的 Git 快照

对应的未关闭边界与统计口径见 [Unit 管线退役阻塞账本](unit-retirement-blockers.md)。以下保留已验证的窄形态和历史对照，不作为合并树的 CI 声明。

E2-01 的具名分支切片已进入本地候选 `1d71f538`。普通 Unit 只接受带完整真实证据的形状：
同一个来源借用跨两个正常继续的分支，在合流后的唯一最后一次 `observe` 结束 Range，再移动
原列表。实际 SSA 顺序为 `observe → EndRange → Move`；标准库和应用交换输入顺序的两次
macOS 原生执行各只释放一次原列表。提前移动、错根、分支内改写或提前退出不获准入；直接
Range 循环的 `continue` 不在本片。凭据每个 Unit 只索引一次，8/16 个真实函数的用例验证
各表访问量最多翻倍，无候选时不读事实表。一个分支裸 `return`、另一个继续到最后一次 `observe` 再移动原列表的窄切片已进入本地普通路径（`dbcba6c5`）。两种布局、两臂互换均通过前端、SSA/LLVM 与 macOS native：提前路径不调用 observer 或 consumer，唯一释放原列表；正常路径把存活的原列表交给 consumer，之后唯一释放。额外语句和提前移动仍不准入，无实验开关或新 ABI。 本地 `3e29a31f` 进一步支持真臂先移动独立的局部 `List<Int>` 再裸 `return`：真边先移交这份独立列表，再结束 Range 并释放实际 backing；假边只在其自身出口释放未移交的独立列表，随后 `observe → RangeEnd → consume(backing)`。两布局 SSA/LLVM 和 macOS 原生验证四个原始分配各释放一次；同根和额外语句仍拒绝。 本地 `ddba1d4c` 的双具名窄形已通过普通入口：同一早退点先结束右、左 Range 及各自来源，再释放两个不同根；继续边各自在真实读取后结束对应 Range，随后移交两份列表。两布局 SSA/LLVM 与 macOS 原生验证释放身份 `[1,0,2,3]` 各一次；同根、早移实际借用根及交换读取或移交顺序仍拒绝。 本地 `ba73ca55` 补齐右根为实际 `own List<Int>` 入口参数、左根仍为局部列表的同一窄形：早退仍先结束右、左借用，析构则先局部后入口；继续边移交实际原值。双布局 SSA/LLVM、macOS 原生核对四个分配按 `[1,0,3,2]` 各释放一次；该旧形态的 Borrow 参数、同根和 `own` 条件仍拒绝。本地 `6eb1f98f` 仅增补同一局部共享 List 上的标准库互补 `take(xs,n)`／`drop(xs,n)`，要求同一已形成的不可变具名 Int 计数。真边先结束两份独立 Range 与实际来源，再唯一析构原 List；继续边各在真实读取后结束，最终只移交原 List 一次。无 feature 的普通前端、SSA/LLVM 与两布局 macOS 原生回归 6/6；同操作、不同计数形式、提前移动及其他未证明形态不准入。 本地 `cb553e1b` 接纳[已形成具名父 Range 的分支局部派生](../../crates/lang-codegen/src/ssa/range_lowering_tests/local_control_derived_branch.rs)：只在真臂同步读取由同一标准库 `take` 派生的子描述符，子 Range 在该调用后、合流前结束；假臂直接读取父 Range，父 Range 在合流后的同一 observer 完成后结束。原 List 仅由接收所有权的调用方参数析构，不在 caller 重复释放。无 feature 定向 2/2，两种文件布局验证真实 SSA、LLVM 与 macOS 原生分配身份 `[0,1]`；错 backing 或在真臂追加第二次读取仍拒绝。 本地 `33a4f62f` 另外接纳真臂相邻的 `borrow val child=take(part,1);read(child)`：两条具名绑定持有独立实际来源，子借用在真臂块退出结束、父借用在合流后的外层块退出结束，假臂不形成子绑定。仅限函数体直接包含的词法块；错 backing、重复读取及不相邻仍拒绝。具名与临时两类无 feature 定向 4/4，均在两布局验证 SSA/LLVM 与原生唯一释放。 本地 `deeb3559` 接纳[具名 Range 迭代内两臂同步共享读取](../../crates/lang-codegen/src/ssa/range_lowering_tests/named_range_loop_observers.rs)：实际两臂进入同一回边，只结束本轮元素；耗尽只结束 provider 及其来源借用，命名 Range 保留到循环后读取完成，再移交原 List。两布局零／两轮 SSA/LLVM 和原生唯一释放验证；计算条件或不同 observer 仍拒绝。相关无 feature 定向 18/18。 本地 `e020fd3e` 接纳[两独立根经两条正常臂合流](../../crates/lang-codegen/src/ssa/range_lowering_tests/local_control_continuing_pair.rs)：两臂只读第一条 Range，第二条首次读取位于真实共同后继；词法块退出先结束第二条及其来源，再结束第一条及其来源，块外按原顺序各移交一个 List。两布局原样及 SSA/LLVM、原生物理释放 `[0,1,2,3]` 的无 feature 测试 2/2；换臂内观察根、换末尾读取顺序或换拥有移交顺序仍拒绝。

E2-01 的独立覆盖：旧 `spare` 未被读取时，本地 `49bd994a` 已在 Rooted 与 MemoryDocument 验证普通 SSA/LLVM。
旧值仅在声明后析构一次；两臂各生成新值，合流后读取并移交选中值，Range 结束后才移动原 backing。
若两臂 RHS 都经同步 Shared 实参读取仍存活的同一旧 `spare`，本地 `5f546baa` 已在两种布局验证普通
SSA/LLVM。各臂先在自身 CallReturn 结束旧值的实参借用，再在自身 RHS 后析构同一原始旧值；两臂的新值
正常合流。真实显式块关闭时先结束子→父借用；只有同一 Planner frame 的下一条直接语句实际移出同一原
容器并正常完成，才授予这两个绑定对应的条件表达式。
Rooted 负控均通过前端：插入共享读取、先移出其他值、显式块内提前返回，均不发布授权。独立 Mac 原生回归
（`325a9ef8`）验证两臂均读取旧值，尾部只读取实际选中的新值；两次执行的 12 条原始分配各释放一次。
读与释放的先后仍由 SSA 验收给出。未运行 Linux 或远端 CI；不推广到普通 flat last-use、嵌套/混合臂，
也不改现有嵌套 Range 或双 Range 的合同。

直接 Range 循环的窄切片已本地支持 `for (item in take(id(xs), n)) { observe(item); if (stop) { continue } }`，其中 `stop` 必须为可解析的 Boolean 名称。
[前端](../../crates/lang-frontend/src/ownership_checking/compilation_unit/dataflow/inline_range_custody.rs)保留唯一末尾跳转的旧合同；`6635a7ba` 另验证唯一前置 `if (stop) { continue }; observe(item)`：实际 continue 不调用 observer、只结束本轮元素并回到原循环头，另一臂正常观察。两种输入顺序验证实际 SSA/LLVM；Mac 原生区分零轮、正常读取 7／9 与全跳过，各原 List 唯一释放。带 else 或计算条件的前置跳转仍不准入；
[Refine](../../crates/lang-codegen/src/ssa/refine/inline_range.rs)要求实际 `continue` 边精确结束本轮绑定和元素，不提前结束 provider、Range 或 backing。
真实 SSA 的真假两边均回到原循环头，原生验证零轮和真假两种两轮路径都只释放原 List 一次。相同窄形态的裸 `return` 也已本地通过：真实早退顺序结束元素、provider、Range 及上游借用，再唯一释放原 List，且不执行循环后代码；正常和零轮继续。同一合同也覆盖 `if (stop) {} else { break/continue/return }` 的实际假边（每次只写一种跳转）；要求空真臂、具名 Boolean 和单一跳转。假边 break 结束本轮及上游借用；continue 只结束本轮并返回原循环头。两布局和 macOS 原生分别验证，正常和零轮继续。非空真臂、计算条件、额外语句、无条件跳转及上述窄 continue 以外的前置跳转未扩展。 同一窄形态另支持条件为真（无 else），或真臂为空时条件为假，可提前返回无符号前缀、无后缀的 `Int` 字面量（含 `0`），要求循环直接处于函数体且后接另一同类型字面返回。两种 provider 顺序核对实际 `ret` 常量；macOS 原生将两轮输入上的早退值 `0` 与零轮、正常耗尽的尾返回 `9` 区分，每次原列表只释放一次。假边单独验证实际返回 `7`、正常或零轮返回 `9`。不放宽负数、计算值、非空真臂或额外嵌套。 两种边均可在同一形状下直接返回本函数一个独立、无模式标记的 `Int` 入口参数；Refine 核对从入口 loan 读取的真实返回值，原生分别返回 `17`／`23`、尾部 `9`。不准入其他局部或计算表达式。本地 `09c19341` 另接纳无 else 的真边直接返回本轮借用交付的 Copyable `Int` 元素，SSA 从真实元素借用先复制返回值，再结束元素、provider、Range 和上游借用并释放原列表；两布局及 macOS 原生区分早退 17 与正常／零轮 9。本地 `99fd58d5` 也以同一合同接纳空真臂、唯一跳转的假边；两布局及 macOS 原生核对真实假边、同一读值与清理次序。非空真臂、计算式和非 Copyable 元素仍不准入。


E2-01 的派生具名 Range 循环另已接入普通 Refine 的窄形态：以子 Range 迭代时从分支直接裸 `return`。
[双布局原样回归](../../crates/lang-codegen/src/ssa/range_lowering_tests/named_derived_range_break.rs)
验证子 Range 的临时元数据借用在构造处已结束；提前路径依次结束迭代借用、子 Range、父 Range 和父 Range 保留的 List 借用，唯一释放原 List，不调用后续消费者；耗尽路径仍走实际观察和唯一所有权移交。Mac 原生验证两路径释放顺序；额外早退臂语句和提前移动保持拒绝。
同一父子具名来源的裸 `continue` 也已验证：两条真实回边都只结束本轮元素，携带同一子 Range 的迭代借用和游标；耗尽后才结束迭代借用，分别观察、结束子和父 Range，再唯一传递原 List。双布局 Mac 原生和严格拒绝对照通过。


E2-02 已覆盖窄形态的混合实参提前返回：无状态单例的共享接收者、已求值的 Rc 工厂临时值、不可变本地 List 的借用返回，以及最后一个实参中的裸 `return`。
[普通 Refine 回归](../../crates/lang-codegen/src/ssa/borrow_result_contract_tests/singleton_borrow_prefix.rs)在两布局核对实际清理：提前路径不调用目标函数，依次结束 List 子借用、List 来源借用、Rc 临时借用和接收者借用，再释放 Rc 和原 List。正常分支走实际调用并唯一移交原 List。Mac 原生用两条路径确认六份实际分配各释放一次；可变 List 本地绑定或提前臂额外语句仍不准入。


E2 普通借用返回新增窄形态：表达式体的同源两层 String 包装 `fun wrap(source: String): borrow String from source = view(view(source))`。
[普通 SSA 回归](../../crates/lang-codegen/src/ssa/borrow_result_contract_tests/nested_string_return.rs)核对两布局的实际入口借用、内层返回借用、外层返回借用与返回值身份，不额外开辟借用或存储，也不提前结束内层。Mac 原生读取并随后移交同一个原 String，确认唯一释放。错根和未覆盖的块式近例仍拒绝。

E2 逃逸回归（本地 `f8d21da9`）：[原样断言](../../crates/lang-frontend/tests/ownership_nullable_alias_escape.rs) 修复单元素 List 的 `break`／`continue` 可绕过清空而使可空借用闭包漏报。两种布局共 20 个对照：真实绕过、零轮及按 SPEC-0392 保留结构边的 `if(false)` 都在 `optional!!` 报 L0137并保留原闭包标签；无借用及无条件清空通过严格所有权验证。近邻测试合计 7/7；未改变运行时所有权、SSA 或一般常量条件规则。 E2-02 的已证明切片纳入本地候选，不扩大到任意 CFG 或 loop。MemoryDocument、Rooted
以普通入口验证同一提前出口和正常路径。提前边先结束子借用、再结束上游来源、最后释放
backing owner，且没有外层调用；正常边调用 consumer、结束同一借用链、再把原 owner 移给
后续调用。caller 按源限定调用 ID 索引，不按每个匹配调用重扫文件根；相邻调用方的退出证明
互相独立。本地 `bd2f8e34` 另外打通具名外来共享 Reader 的单借用实参正常调用；两根三借用使用真实同次清理凭据。本地 `310b1e32` 又以普通路径通过一个受限提前返回组合：第二实参对应显式 `own Int`，真实提前边不派发，在三借用结束后释放原 List；正常边真实调用后移交原 List。`c329b68d` 在同一窄形态支持共享 `Int`：正常边实际形成且首先结束标量借用，提前边没有这第四条借用；其他模式与控制流不扩大。进一步边界见
[同步 Borrow 实参](synchronous-borrow-result-arguments.md#本地候选后序实参裸-return)。

2026-11-30 本地 `1a5aadc9`：具名 Shared Reader 的后序实参继续臂可使用精确的受检
`Int` 字面量加法（`1 + 0`）；修复前同一源码先缺前端凭据，补齐后仍在 SSA 报
`UnsupportedNode`。准入要求同一调用、源与临时借用的正常边收据，不把加法改成常量或
将其移到提前返回边。双布局普通 SSA 和 Mac 原生
[定向回归](../../crates/lang-codegen/src/ssa/loan_receipt_borrowed_tests/member_argument_return.rs)
通过：正常路径仅成功后开始标量借用并实际调用，提前路径不形成标量借用且按原合同清理。
此证据不推广至任意计算式、跳转或循环；未运行远端 CI。

本地续验：`ccab47c5` 的 8／16 个真实 Refine 调用者规模测试确认，可空形参中的临时
Shared 借用只建一次 Unit 索引；准入与发射各查询一次，保留存在性与唯一性检查的区别。
`6d3fbbef` 与 `377b7db5` 的[直接 Range 迭代回归](../../crates/lang-codegen/src/ssa/borrow_result_contract_tests/range_custody_leaf_reference/direct_iteration.rs)
验证布尔绑定的透明括号，以及观察元素前的有条件裸 `return`。两布局中，正常路径仍先观察再结束
元素借用，提前路径跳过观察并依凭据结束绑定、元素、迭代及上游借用，再唯一释放 backing List；
带计算的条件、有 `else` 或带值的前置跳转不由这两片放行。定向 SSA 和 Mac 原生通过，未运行远端 CI。

本地 `73c69dad` 的 BR-04 实测边界新增两层稳定具名 Map receiver 与 `Packet.text` 词法 child；实际同根 Shared 链结束后才消费 Table，存活时消费仍为 L0135。细项及实际正负证据见 [BR-04 增量账本](../../conformance/refine-extended/coverage-checklist.md#br-04-两层具名-map-字段与-packet-投影-child本地-73c69dad)，不代表一般字段投影、真实 Project 路由或 main 交付。

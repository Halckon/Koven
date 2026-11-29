# Unit 管线退役阻塞账本

> **性质**：本地实现差距与暂留清单，非规范 · **状态**：current · **读取时机**：评估 D10/E2/E3 收口或删除旧入口前 · **唯一真源**：本页列出的源码见证、测试与 Git 快照

2026-11-24 对照本地三线集成候选，包含 D10 闭包槽迁移 `7ac2ff75` / `97bfb279`、
E2 标准库同步 Range 用例 `ab7414be` 及 E3 借用接收者迁移 `20c5f44b`；同轮条件闭包补齐以 `e798be13` 为基线。
2026-11-26 已按本地整合 `e62c9820` 对账。这里区分保留的见证、已退役的旧用例和设计上未承诺的能力；不是 main 的交付或远端 CI 结论。只登记已经确认的阻塞，
不把未重核的旧用例全称为缺陷，不把设计未授权的能力当成待放行。

| ID | 暂留或尚缺 | 精确源码与实测边界 | 销账所需的证据 |
|---|---|---|---|
| D10-01 | 循环上不同闭包环境及其借用来源的运输 | 已退役的旧 `phi_edges.rs::loop_phi_completed_body_edges_use_the_replacement_environment`：历史上 fallthrough / continue / break 均在 Unit 报 L0164；现已迁移原样 fallthrough、直接 Continue 和直接 Break 的普通 SSA，后两者另有 Mac 原生验收。 两个原样在落底/continue 借用本轮局部来源逃逸的旧误接收已退役，现代 [L0135 及同轮合法对照](../../crates/lang-frontend/src/ownership_checking/compilation_unit/formed_tests/iteration_local_replay.rs) 覆盖两布局（`0b566200` / `726d7678`）。原 386 B 的 `loop_phi_layout_separates_captured_owner_slots_for_prior_and_current_environments` 已退役：双布局原样在本轮局部 `xs` 处报 L0135，无可验证产物；合法的逐轮拥有式对照（`fd6249e9`）分别运输真实前代 `g` 和当代 `f`，每轮新 List 只移入当代环境。独立双布局 SSA 测试区分零轮的两个薄指针、一轮的薄／拥有式对，以及稳态两个同布局但不同的实际拥有槽；在真实回边运输前代与新形成者，耗尽后保持身份与析构顺序。原生证据沿用既有验收。此对照不延长本轮局部借用，也不替代另一项独立的历史来源清理见证；后者暂留。复核独立直线替换：常规赋值提交没有保留 RHS 的 owner 身份，现行 owner 观测又在进入 RHS 前只认可已注册循环事务，不能把它当成可复用的直线移交证据；须先有真实形成凭据、再绑定实际赋值提交。隔离探针（`ca8929f5`）已在两布局验证直线单次 List 捕获：实际建立共享借用并通过闭包体检查后才到绑定提交；来源先移动或闭包体失败均不提交、无可用产物。此证据不覆盖赋值或跨轮。直线覆盖对照已实测：若覆盖前未用旧 `f`，它在声明后就 ASAP 释放，赋值时无旧实例可核；不能把这条路径当成旧值到新值的运输。后续隔离对照（`b6914e57`）两布局、两臂都在形成新闭包时持有同源的旧借用，实际调用仍使用旧闭包，新借用存活到臂退出；只验证前端活跃身份，不覆盖跨轮。随后原样 MemoryDocument 实测规划器在同一 RHS 结束点依次清理旧 f 和原 xs，却到最终调用返回才清理新 f：所选闭包明明仍借用 xs。该直线同根缺口已在本地整合 `cd404736` 修复：仅封闭凭据匹配的普通函数体准入；两布局的默认 SSA/LLVM 及 macOS 原生正例通过，实际列表持续存活至最终调用并唯一释放。显式嵌套块后还有外层读取时不发凭据，列表保留至外层读取后清理。此证据不覆盖跨轮；循环相关旧用例仍保留。 | 分别确定合法范围。对合法原源，验证实际边上的环境与来源身份、被替换值的终止和清理；不能把原正例仅改成负例。 |
| D10-02 | 分支闭包合流、嵌套环境、借用 callable 实参 | 已退役的旧 conditional_cleanup 模块：原样 `if/when` → `val f` → `val chosen = f` → `chosen()/invoke(chosen)` 的三个变体已本地迁移；内层双条件三叶原样也已迁移；`previous` 快照与逗号 `when` 短路替换原例已迁移；branch-local closure chain 的旧误接收已退役：原样双布局按 SPEC-0363/ADR-0034 在局部 `inner` 报 L0135、无可用产物；合法同臂调用对照验证实际借用和清理次序（`77689d6c` / `be632404`，未改 SSA）。 原 `enclosing_leaf_snapshots.rs`（现已移除空模块） 另保留嵌套 callable 环境见证；202 B formation-choice 旧接收已退役，原样严格 Unit 报 L0138；合法父槽共享借用对照验证实际选中地址和退役顺序。 | 对照原闭包、实际捕获来源、未选分支不读取的条件、终止及析构顺序。不同环境布局不能仅靠放宽同型合流条件。 本地 `ef88fdcf` 已通过[无循环的窄混合 wrapper](../../crates/lang-codegen/src/ssa/unit_lower/closure/mixed_owned_wrapper/tests.rs)：真臂捕获原 List，假臂调用无参薄指针工厂，再由同一外层 move 闭包调用；双布局 SSA/LLVM 与 Mac 原生验证真臂读取时原 List 存活、假臂在薄指针调用前唯一释放原 List。互换分支、额外调用、工厂返回拥有式环境及实参提前终止均无此凭据；不证明回边上的混合环境运输。旧 `alternative_owned_captures_defer_when_phi_loses_exclusive_paths` 已以 [403 B 原样、两布局默认 SSA](../../crates/lang-codegen/src/ssa/unit_lower/closure/alternative_owned/tests.rs) 替代：真实 flag 两臂各仅从同一入口 `xs` → `base` 取得一个 owning wrapper，另一槽保留原薄指针；各臂独立调用并析构唯一对应的 outer，不单独释放 `xs`、`base` 或 wrapper。不是从只读父环境移出，也不替代相邻可同时存在实例的保守拒绝或有限捕获图正例。 |
| D10-03 | 旧前端公开入口及实例级清理见证暂留 | `check_types`、`check_ownership` 未退役。单文件公开 `resolve_names`、最终类型准入 `complete_file_types` 与其返回类型已退出候选的生产公开面；Unit 仍复用 crate 内逐文件名称解析。旧实例地址／槽位断言仍由 [crate 单测](../../crates/lang-frontend/src/ownership_checking/legacy_map_replacement_tests.rs) 独立覆盖；共享闭包测试 harness 与 [Map 集成矩阵](../../crates/lang-frontend/tests/map_closure_lifetime_matrix.rs) 使用 Unit。恢复 AST 不再是旧 API 阻塞，见表下注。 | 保留原用例的实际动态环境之 formation／slot／end 身份，不用仅有清理顺序的 Unit 断言代替。删公开入口前复查全仓消费者，共用实现另保留。 |
| E2-01 | 普通借用来源进入 Range carrier | 本地已打通固定直线的短期消费与显式 `borrow val`：普通应用可写 `observe(take(id(xs), 1))`，也可把同样的 `take` 结果绑定后使用。真实 `id` 的两级来源持续到消费或绑定结束；提前移动原 owner 仍拒绝。见 [内联 Range](synchronous-borrow-result-arguments.md#本地候选range-的内联借用来源)。 | 仅含同步标量借用调用并正常合流的两臂已有验收；直接 Range 的有限循环／退出及可信库的有限返回已分别本地验证，不能外推。早期对照在一臂只移动并重初始化独立的 `other` List、随后读取原 `backing` 的具名 Range，曾在读取后的 `consume(backing)` 报 L0135，未发布借用结束计划或进入 SSA。上例同时超出臂和尾部限制，各自独立拒绝。保留原尾部、让重初始化的 `other` 自然析构的有限形态已在本地 `41c9f1ee` 通过：真臂实际 Move 与重新初始化，取两条真实正常边和合流中的同一原 Shared 借用，之后按 `observe→RangeEnd→consume(backing)` 结束与移动。双布局 SSA/LLVM、Mac 原生双臂读取 7、五个实际分配各释放一次；直接移动或改写正在借用的原 List 仍拒绝。本地 `01e9b3c9` 进一步允许该固定形态末尾直接消费同一独立 `other` 一次，真实顺序为 `observe→RangeEnd→consume(backing)→consume(other)`；双布局和 Mac 原生验收真臂新值、假臂原值，各物理分配只释放一次。`699940d2` 对同一独立绑定允许两臂各自实际移动和重建：合流仍持有原 Range 借用，随后按同序移交；两布局和 Mac 原生验证两臂分别保留长度 3／4，六个分配各释放一次。任一分支移动实际 backing 仍报 L0135；其他尾部和控制流不开放。 两臂实际观察同一具名 Range、真臂随后直接 `continue` 的窄形也已本地接入普通 Refine。真实继续和自然回边只结束对应观察借用和本轮元素，不结束 Range 或原 List；耗尽后按原合同观察、结束 Range 再唯一移交。双布局零轮及两轮 SSA／LLVM／Mac 原生通过；计算条件、错观察、额外观察或其他跳转仍拒绝。 派生具名 Range 作为实际循环来源、在单一具名条件上裸 `break` 的窄形已通过普通 Refine：跳出只清理本层迭代；之后分别读取并结束实际子／父借用，再唯一移交原 List。双布局完整 SSA、LLVM 与 Mac 原生区分早退和耗尽；提前移动或分支额外副作用仍拒绝。 |
| E2-02 | 后序实参提前终止时的借用交接 | [List handoff](../../crates/lang-codegen/src/ssa/borrow_result_contract_tests/range_custody_leaf_reference.rs) 已验证直线与精确后序裸 return。单接收者前置见本地 `0bb2fc41`；[实际联合回归](../../crates/lang-codegen/src/ssa/loan_receipt_borrowed_tests.rs) 在普通入口验证导入的 Borrow Reader、独立局部 List、具名 Boolean 条件与单一裸 return：`reader.observe(id(xs), if (stop) { return } else 1)`。本地 `310b1e32` 的提前边依次结束 List child、List source、Reader child 后释放原 List，正常边才派发并移交同一 List；两边不结束继承的 Reader 借用。`c329b68d` 的 Shared Int 临时借用与 `73c2ca4d` 的同函数独立、不可变 Shared Int 入口参数（`else n`）都只在继续边形成标量子借用并首先结束；后者从实际入口 loan 重借、无临时复制，两边不结束继承的 Reader 或标量入口 loan。双布局 SSA/LLVM 与 macOS 原生均已有证据。 固定的同根互补 `take/drop` 后序裸 return 已通过普通 Unit 两布局 SSA／LLVM 与 Mac 原生；两条借用链终止后早退唯一释放，正常调用后唯一移交原 List。同操作和不同计数仍未开放。进一步支持同一已形成 List 的真实普通共享借用与由其返回借用派生的授权 Range 共同传参：早退不派发，先结束 Range 链再结束 List 链、唯一释放；正常实调一次且两链终止后唯一移交。两布局普通 Refine、SSA／LLVM、Mac 原生通过；错误提供者、错误移交、其他控制形态仍不由此准入。 同文件中的独立双 Range 与混合借用函数各自形成并核对真实凭据，不串用所有者或清理点。两布局实测各早退和正常路径的四个物理分配各释放一次；同文件错误移交或独立文件错误仍阻止发布整单元事实。 普通借用登记只索引当前源码新增的记录，仍核对调用与实参的完整来源；8／16 个实际源文件在两种输入顺序的计数是 16／32，所有正常借用结束保持原身份。前端普通接收者登记也按当前源新增记录索引，8／16 个实际文件的两种顺序同样为 16／32 次，并保留接收者和正常结束顺序。独立的借用区域索引也限制在当前源区间并保留全局下标；普通跨文件调用和接收者测试中，8／16 源文件的两张表各访问 8／16 条。以上均是访问计数，不是耗时基准；不改接收者激活或 Codegen 索引。 | 实测仍拒绝额外实参、Resource Reader、外来 List 来源，以及 Shared Int 的计算型或同型但不同来源的 else（L0164）；不外推其他接收者、实参或控制流。 |
| E3-01 | 普通 Unit Compatibility 函数体仍有生产消费者 | [E3 对账](ownership-refinement-status.md)：原样借用 receiver 的同方法或两个不同的无实参 Shared 方法双调用在本地已迁至 Refine；双调用的精确首方法唯一裸位置 Int 字面量（正式形参 `own Int`）、第二个不同直达方法无参，已在本地普通 Refine 两布局通过 SSA／LLVM 与 macOS 原生；同一继承 loan 连续转发，结束与 owner 释放仍在调用方各一次。本地 `dad3fcfc` 又迁移同一继承 Shared 借用的两个不同直达方法、各自恰一裸位置 `own Int` 字面量：两布局普通 Refine、SSA/LLVM 与 macOS 原生均通过，借用及原值仍只在调用方各清理一次。无独立触发的三次调用、先无参再带实参以及其他未验证的实参形态仍不在本次迁移范围。固定非 Resource class 的 Map/Rc 先替换、非空臂两句先观察再清空（`46bb895d`）、同型无参 Owned 工厂覆盖（`c3eacec8`）与两个 Int 实参中精确两臂继续的构造（`0056255f`）已局部迁入 Refine。`7da6aa51` 另迁入清空后只按同一根新 nullable SSA 值判空、观察并输出的固定形态；分组判空或含额外工作仍保留原路由。同型 Owned 工厂的单个位置 Int 字面量，以及两个裸 Int 字面量之和不溢出的精确加法已接入普通 Refine；有调用、溢出和其他计算／有参工厂、旧双 `while(true) { return }` 构造前缀仍有 Compatibility 对照；分组具名 Boolean 且两臂 `break` 后继续的精确构造形态已由本地 `996900c3` 迁至普通 Refine（双布局 SSA/LLVM 与 Mac 原生通过），分组的提前返回对照不在本片范围；显式 deinit 同形前端仍 deferred。固定样例通过不代表整个兼容家族已无消费者。 | 无强制路由地对比原始混合源码的路由、SSA/LLVM 及必要的 native 行为；只有证明对应消费者消失才能删除旧函数体路径。共享类型、闭包、常量设施另行区分。 |

D10 在前一轮快照按 [ownership_iteration](../../crates/lang-frontend/tests/ownership_iteration.rs) 内直接或经
helper 调用旧 `checked()` 的命名测试清点为 **51 项 / 14 个模块**。一个测试可包含多个原源码变体；
这不含该目标内的 Unit-only 用例，也不等于全仓只剩这些旧入口调用。该批仍用 Single 类型和所有权检查保留原见证；名称阶段换为公开 Unit 路由，保留其真实局部符号身份，退役直线、同轮条件、立即调用、闭包实参前缀及条件别名、两层条件及拥有式移交和分支替换原例及下述旧误接收用例后，当时该集成目标 122 项测试全过。随后仅针对四项已有替代证据的旧误接收完成退役；`e62c9820` 的目标共 118 项（一次定向实测命中一项，其余 117 项未在该基线上重跑）。按 `1209128f` 的实际调用关系复核后，仍有 **47 项 / 14 个模块**直接或经 helper 使用该集成目标的旧 `checked()`；迁移下述原样循环入口的逐臂见证后，有 **46 项 / 14 个模块**；迁移原样同源拥有式耗尽见证后剩 **45 项 / 14 个模块**；随后迁移原样两次选择的闭包来源见证后剩 **44 项 / 14 个模块**；逗号 `when` 的原样用例迁移后移除空模块，余 **43 项 / 13 个模块**；迁移外层 Borrow 元素的原样嵌套替换见证后剩 **42 项 / 13 个模块**；迁移互斥递归拥有闭包的原样见证后剩 **41 项 / 13 个模块**；三条只读环境误接收退役后剩 **38 项 / 13 个模块**；再退役 formation-choice 与两条薄字段循环误接收后，随后退役条件薄字段空循环及独立的跳转见证，再退役同源兄弟闭包包装误接收及空模块，曾剩 **32 项 / 12 个模块**；再迁移原样递归拥有闭包根槽后，曾剩 **31 项 / 12 个模块**；原样前代／当代槽位见证迁移后，曾剩 **30 项 / 12 个模块**；再退役父拥有 List 的非法二次 move 及空模块后，曾剩 **29 项 / 11 个模块**；再迁移原样两代环境进入拥有式包装、随后跨独立第二 provider 的原样见证后，曾剩 **27 项 / 11 个模块**；再迁移原样分支来源经两级拥有式闭包跨轮的见证后，曾剩 **26 项 / 11 个模块**；再迁移同一 170 B 三条旧见证后，曾剩 **23 项 / 10 个模块**；再退役三个循环局部借用逃逸的旧重放见证后，曾剩 **20 项 / 10 个模块**；移除同一 386 B 原样的重复前代／当代来源见证后，曾剩 **19 项 / 9 个模块**；退役原样 263 B 工厂选择只读父槽误接收后，曾剩 **18 项 / 8 个模块**；迁移下述首轮 Break 混合拥有式闭包原样后曾剩 **17 项 / 8 个模块**；再迁移下述 253 B 命名 List provider 循环原样后，曾剩 **16 项 / 8 个模块**；再迁移下述 459 B 同一形成点共享捕获原样后，曾剩 **15 项 / 8 个模块**；再迁移下述 230 B 无条件共享闭包替换原样后，曾剩 **14 项 / 8 个模块**；随后迁移 259 B 外层跳过原样后曾剩 **13 项 / 8 个模块**；循环体完成的三种原样覆盖后退役旧复合见证及空模块，当时剩 **12 项 / 7 个模块**；退役条件闭包 Break 原样后曾剩 **11 项**；自然退出原样退役后曾剩 **10 项**；Continue 原样退役后曾剩 **9 项**；两轮替换原样退役后曾剩 **8 项**；字段 1 的嵌套捕获见证退役后曾剩 **7 项**；原样可空闭包跨轮见证退役后曾剩 **6 项**；提前返回的拥有式闭包实参见证退役后，现剩 **5 项**使用该目标的旧 `checked()`（4 个测试模块及提供共享 helper 的根模块）。旧 Map 动态实例见证另在 crate 单测。12 不是全仓余量、独立缺陷数，也不等于逐项复验。原样 444 B 的两布局默认 SSA/LLVM（`f89f3be7`）及[独立 SSA 见证](../../crates/lang-codegen/src/ssa/refine/build/container_for/first_borrowed_rebind/owned_nested_loop/selected_list/tests.rs)（`b55bf95f`）以真实互斥分支的 List 合流列、g/f 拥有槽和回边取代旧三次 selector copy；后续 flag 不改变已存 owner，耗尽调用／释放同一 f 且不重读选择器。仅移除对应旧见证，未跑原生。170 B 双布局默认 SSA/LLVM（`98280cf3`）证明首轮捕获入口 g、续轮捕获上一轮实际重置的 g，分别在形成之后只退役旧 f 再重置 g，两个实际头参数独立运输；零轮和非零耗尽均先结束 provider，再处置尚独立的 g、调用并退役相应 f。薄地址无额外运行时析构，旧捕获槽与快照 ID 用实际拥有字段和边代替；保留同模块严格 Unit 漏重置 L0131 对照。D10-01、D10-02 的
本次旧源探针共 11 个原样变体：6 个停在所有权、5 个停在 SSA lowering，均未达 native；
这不是 11 个独立语言缺陷或剩余测试的全量复验。 D10-01 补证（本地 `df499bde`）：旧 `loop_phi_entry_keeps_conditional_capture_sources_separate` 原样在两种严格 Unit 布局中通过前端，捕获来源仍分别是 `xs` 和 `ys`；随后普通 SSA 均在完整条件初始化式 `if (flag) ({ read(xs) }) else ({ read(ys) })` 报 `UnsupportedNode`，尚未进入循环 lowering，也没有原生验证。相同初始化式的单次末尾 调用对照通过；现有路径在各臂内直接形成、调用及清理，不运输合流后的 callable。 原循环必须只选一次、只形成一次选定环境，在零轮或多轮后仍由最后一次调用使用它， 然后才清理其借用与来源。随后双布局的实际 drop 计划显示两条分支各自都在 `BranchExit` 释放 `xs` 和 `ys`，包括选中闭包仍借用的 List；末次 `CallReturn` 只有 `f`，回边与耗尽的 provider 清理正常。只阻止该分支所选 List 的早释仍不够：普通状态合流按前驱共有根取交集，会丢掉两条不同的选中根。须逐臂保存实际拥有者与借用，末次调用后消费对应记录；上述缺陷复现时 SSA 尚拒绝，未观测到原生错误。邻近的显式不可变 alias 形态已在本地 `550daf12` 打通：只读、丢弃元素的共享 Boolean List `for` 体内一次调用，循环外再末次调用；各臂只形成一次，循环耗尽结束 provider 借用，末次调用后才释放所选环境与来源。双布局默认 SSA/LLVM 和 Mac 原生零、一、三轮通过；循环体加第二条调用仍不放行。其后本地 `9e0594d4` 已打通原样无 alias 的 `var f`：须证明两个实际调用引用同一词法槽且没有重绑或逃逸，循环外最后一次调用才释放环境；原样双布局普通 SSA/LLVM 和相应 Mac 原生零、一、三轮均通过。独立定向 `original_invariant_header_preserves_both_guarded_capture_roots` 已双布局验证同一个实际选择器、互斥臂各唯一真实闭包和不同的来源拥有者，以及各自实际入头、回边保留的身份。仅退役该旧 phi 用例；邻近退出和跨轮换绑的见证保留，原生证据沿用前次，不重跑。另一合同 `phi_capture_slots_distinguish_same_source_in_alternative_lambdas` 在两个独立 `move` 环境捕获同一个 `xs`，循环体只写标记；原样双布局前端通过，默认 SSA 在完整初始化式（130–184）报 `UnsupportedNode`，未到循环或原生。不能以共享、不同根、体内调用的准入代替两臂拥有式槽身份。无循环、有显式 alias 的独立同源合同已在本地 `1d2739f5` 验收：真实两臂各自移交同一拥有者到不同环境，只有选中环境递归释放；双布局 SSA/LLVM 与 Mac 原生通过，缺少捕获或提前移动的负控不获凭据。随后本地 `39b050df` 已打通原样无 alias、只写标记的循环：两个实际拥有式槽一直保留到所选环境的末次调用。两布局 SSA/LLVM、对应原生真假零／三轮通过；若在循环内调用则仍不发布该凭据。[同源槽位迁移测试](../../crates/lang-codegen/src/ssa/guarded_capture_unit_retirement_tests/same_root_owned.rs) 在两布局追踪实际选择臂各自独立的闭包类型、thunk 与环境值，确认字段 0 都取自同一原入口拥有者。普通 provider 的实际耗尽边保留该环境，结束 provider 借用后调用并唯一析构同一环境。正式 LLVM drop glue 从各自环境字段 0 取出并释放该原拥有者，没有另行释放原具名变量。只移除 `phi_capture_slots_distinguish_same_source_in_alternative_lambdas`；相邻跨轮测试保留。结构验收未复跑已通过的衍生 native。递归拥有闭包的独立 290 B 原样已迁移：两布局默认且验证过的 SSA 在零轮只消费原薄指针；首轮与回边按同一实际头参数运输各自新建的 f，耗尽后调用并唯一析构同一 f。实际布局链仅由 f 的拥有槽 0 持有 g、再由 g 的拥有槽 0 持有本轮 xs；g 与 xs 无独立释放。旧布局的 absent selector 由真实零轮边绕过两个形成点和稳态头而保证。仅退役 `nested_phi_capture_drop_uses_the_root_layout_slot`，已有原生证据沿用 `2a80da3b`。

D10-01 的 `sibling_source_loans` 两个非法跨出用例已退役（`3d6aad67` / `3f520e57`）。严格 MemoryDocument 与 Rooted 都在两处
捕获 `xs` 上报 L0135，并共同标注循环体内原声明。合法同轮闭包验证两个实际环境各自结束借用，
两个调用顺序均只有第二次调用完成后唯一释放共同来源。
第三个原样（292 B）也已退役：双布局在两处真实逃逸引用报 L0135，均标注同一个循环局部声明，无可用产物。[同轮合法包装](../../crates/lang-codegen/src/ssa/guarded_capture_unit_retirement_tests/same_round_sibling.rs) 验证两个真实共享 loan 各随不同子环境移入包装槽，指向同一个实际 xs；调用并销毁包装后才唯一释放 xs。旧回放中跨出 break 后的条件析构候选不代表合法路径，不延长词法作用域。

D10-01 可空闭包跨轮旧例已退役。原样 584 B 保存在[普通 Unit 回归](../../crates/lang-codegen/src/ssa/unit_lower/orchestrate/local_nullable_intake.rs)，两布局在 `chosen` 处拒绝 L0138（只读父环境的嵌套 move），不发布可执行产物。合法对照由普通 Unit 入口验证真实 SSA 和 LLVM；同一闭包形成点在两轮产生两个实例，旧环境由可空循环头列取出、实际调用后仅释放一次，更新的实例在耗尽后释放。Mac 原生零轮与两轮证明旧、新两个 List 背衬的实际指针身份与各自释放次序，保留 caller 的 flags 所有权。限于已证明的直接携带形式，不包括 callable Value 形参或一般可空 callable ABI；未跑 Linux 原生或全量 CI。

D10-03 更正：`118f74ba` 已把 `error_nodes_do_not_create_ownership_cascades` 迁到
`analyze_unit_recovery`，MemoryDocument 与 Rooted 都复验通过。普通严格入口仍拒绝 malformed
输入，恢复入口单独保留原「无额外所有权级联」断言。Map 六种替换／退出组合仍各跑两种
Unit 布局；原旧实例地址／槽位 oracle 移到既有 core 单测流程，保留同一组原源码与断言。

D10-03 另有一个需分开判断的旧用例：`call_entry_transports_owned_opaque_function_without_guessing_a_lambda`
中的 `own cb: move () -> Unit` 能通过严格 Unit 前端，但入口规划在该参数上报
`UnsupportedNode`。[ADR-0034 §4](../adr/accepted/0034-refine-closures-and-callable-views.md#4-value-位置保留-concrete-identity)
明确将 Value callable 参数排除在现有 ABI 外。旧的环境身份与 `CallReturn` 清理断言暂留；
不能把入口拒绝当作这两项断言的等价迁移，也不为退役而打开 owned ABI。无 `own` 的 Borrow
变体走同一 ADR 的非拥有 callable view，单独验收。[独立的原样循环头见证](../../crates/lang-frontend/tests/ownership_iteration/phi_layout.rs) `loop_phi_layout_keeps_uncaptured_owned_parameter_in_header` 要求同一具名入口拥有者 `action` 留在 Header，形成来源为空但拥有者并不缺失，耗尽后仍调用它。[Borrow callable view 对照](../../crates/lang-codegen/src/ssa/guarded_capture_unit_retirement_tests/callable_slots.rs)不拥有传入值；[已迁移的不变闭包循环](../../crates/lang-codegen/src/ssa/guarded_capture_unit_retirement_tests/conditional_alias_for.rs)有真实形成来源。两者均不能替代该旧见证，保留。
[旧快照用例](../../crates/lang-frontend/tests/ownership_iteration/replacement_snapshots.rs)
`snapshot_binds_the_full_rhs_even_when_its_capture_origin_is_opaque` 也含 `own cb`，但另有不能丢掉的
合流合同：两臂都绑定完整 RHS，只有本地形成的一臂提供捕获来源，opaque 臂不应被编造来源。
仍保留原见证；正常入口拒绝或只检查本地闭包一臂都不能替换它。

旧 pending-callee 的两个原样 `f(consume(f))` 和条件臂 `consume(f)` 已退役
（修复 `b5e7633f`，退役 `fae25771`）：具名的实际 MoveOnly 闭包在实参求值期间
持有共享借用，两布局均在试图转移的 `f` 上报 L0135，不发布可执行交付。正常 Borrow、
调用后 Move 与实参提前返回均有近邻对照。仍保留同文件的 opaque own 参数身份。
旧 `pending_owned_closure_drops_slots_only_before_value_delivery` 已由[原样普通 Unit 验收](../../crates/lang-codegen/src/ssa/unit_lower/orchestrate/pending_owned_intake.rs)替代。
两种布局都对原样 269 B 验证实际分支、临时拥有者和不同的具体 callee：第二实参提前返回只清理已选环境，不发起调用；
正常 dispatch 移交同一环境且调用方不再析构，被调方调用后唯一清理。Mac 原生四种组合证明未选 List 先释放；
正常调用读取的正是仍存活的选中 List，提前返回不调用，两种路径各只释放所选 List 一次。环境为内联值，无独立堆分配。
范围限于精确的内部具体布局实参与后续裸 return，不等价于普遍 opaque 拥有形参或跨布局合流；
无 Linux 原生或全量 CI 声明。标量 Borrow 的原 SSA 正例与 Unit 型参数的不支持边界照常覆盖。

**D10 剩余 5 条旧见证：按缺失的正式合同退役，不把入口拒绝、借用对照或测试观察器当作替代。**

| 合同 | 旧见证 | 当前边界 / 退役条件 |
| --- | --- | --- |
| 调用交付与唯一清理 | `call_entry_transports_owned_opaque_function_without_guessing_a_lambda` | 具名 opaque owner 必须在实际 CallEntry 传入且由同一 owner 在 CallReturn 唯一清理。ADR-0034 的 Value 入口明示不支持，不适用 Borrow view。 |
| 循环头不变携带、循环替换 | `loop_phi_layout_keeps_uncaptured_owned_parameter_in_header`、`loop_phi_layout_keeps_opaque_owned_parameters_and_bindings` | Unit 已有参数来源和循环活性；不能用它们代替拥有者的实际入头、回边与出口绑定。需把真实前驱状态与同一声明来源配对；交换用例还有两个不同 owner 的运输。 |
| 完整 RHS 安装 | `snapshot_binds_the_full_rhs_even_when_its_capture_origin_is_opaque` | 已有原样来源诊断对照；它没有证明选中整值安装到同一 owner 后仅一臂持有本地捕获。需以真实安装状态和选中臂共同验证。 |
| 嵌套捕获与提前退出 | `nested_known_and_opaque_capture_defers_until_full_origin_is_saved` | 原样 Unit 验证通过但未给出旧精确延期，且仍有迭代与 drop 事实；不能把后续 Unsupported 当作等价。需在实际 Break/零轮边证明内外 owner 绑定，或在发布不可用的执行事实前正式拒绝。 |

这里的参数来源不等于 owner 身份：[现有 Unit owner 观察器](../../crates/lang-frontend/src/ownership_checking/compilation_unit/dataflow/drop_planner/owner_transport.rs)的 `parameter_owner` 只为内建 `String` 建立身份，其他类型会拒绝该观察路径。不能用闭包来源和 Drop 事实拼出 opaque owner，也不能靠放宽观察器完成迁移。

**先验收直线调用，只覆盖第一条。** 保留原样 `run(own cb) { val used = cb() }`，验证普通路径真实交付拥有值、`cb()` 不消费该值，且正常调用返回后恰好析构同一资源一次。用两个布局不同、析构可观察的闭包，按运行时条件交给同一个普通 `run` 实例；每次只调用并析构选中的环境。按布局专门化多个实例或改用 Borrow view 都只是对照。独立 SSA 校验须拒绝漏析构、重复析构或先析构后调用。其余四条仍各需真实循环携带、交换、RHS 安装或嵌套提前退出的证据。这是退役验收条件，不更改 [ADR-0034 §4](../adr/accepted/0034-refine-closures-and-callable-views.md#4-value-位置保留-concrete-identity) 或 [ADR-0009](../adr/accepted/0009-concrete-closure-internal-abi.md) 的现有边界。

D10-02 已迁移旧 `pending_temporary_capture_loan_end_names_its_created_environment`，只移除对应 Single 测试。
原样 `(if (flag) ({ read(xs) }) else ({ read(ys) }))()` 在[严格 Unit 前端](../../crates/lang-frontend/src/ownership_checking/compilation_unit/dataflow/computed_callee.rs)和[默认 Unit 后端](../../crates/lang-codegen/src/ssa/guarded_capture_unit_retirement_tests/computed_callee.rs)双布局验证：只求值一次条件，各臂持有自己的实际借用、调用并析构同一个临时环境，再释放两个 backing owners；只合流 Unit，不发布无守卫的 End。
SSA/LLVM 已通过，衍生 native 的真、假两臂各读对来源，四次分配各释放一次。同根、常量条件或一般 computed callee 不放宽，也不改 ABI。

已迁移旧 `pending_conditional_closure_keeps_sources_until_call_or_argument_transfer`；
对应 Single 测试仅移除此一项，见 `e15446e4`。
第一种原样源码先建立 `first` 与 `second`，再调用
`(if (flag) first else second)(if (early) return else 0)`。实现 `136cc791` 已进入本地整合，
修复选中来源过早清理。严格前端在两种 Unit 布局下验证选中环境留到正常 CallReturn 或提前
ControlTransfer；每条边先结束捕获、清理环境，再释放来源，未选环境仍保留原入臂清理。
双布局原样源码通过普通 Refine、SSA 验证和 LLVM，正常仅调用选中环境，提前边不调用。
附加观测的衍生 native 源覆盖选择条件与提前返回的四种组合，核对八次独立分配均唯一释放。
这不是临时 callee 或 E2 已交付借用实参的合同，不改变闭包 ABI。第一种的后续实参
若两臂均继续，原样源码也在两种布局通过；没有凭空生成提前出口，衍生 native 四组独立验证
左／右闭包各实际收到 1 或 0，8 次独立分配各释放一次。旧源码的 2×2 四组与新 FE/SSA
测试逐字相同，条件见证由真实互斥路径替代。

第二种原样源码将 `if` 选出的新闭包作为普通声明 `invoke` 的 Borrow 实参。实现 `8e326c2c`
将前端真实分支上的闭包与实参临时值的 Shared 借用绑定，实例规划保留两种具体调用方环境，
普通 Refine 则在每臂分别创建现有 `CallableView`，正常边调用同一 `invoke` 实例，提前边
不调用。实际边均先结束视图借用，再清理环境、释放来源；不合并两种环境或修改 ABI。
原样后续实参提前返回／正常求值各跑两种 Unit 布局，全部通过实际 SSA 验证及 LLVM。
附加观测的衍生 macOS native 覆盖早退版四路和正常版两路，12 次真实分配各释放一次。

另一旧测试 `conditional_closure_drops_only_the_selected_source_after_call` 的三种原样
（`if` 直接调用 236 B、`if` 借用调用 242 B、无 subject 的 `when` 直接调用 246 B）与新前端/SSA 测试逐字一致，双布局通过普通 SSA 验证与 LLVM。
三个衍生 native 用例各覆盖真假两路、只调用实际选中的闭包且每次分配只释放一次；借用调用单独验证视图结束在环境和来源释放前。
仅接受相邻三个不可变声明、单次定点调用或同一声明的借用视图，不推广一般别名或 `when`。仅移除对应旧测试一项（`fc097a73`），同文件其他见证保留。 同文件另一原样 241 B（`ee281c4a`）已在两布局验证 SSA/LLVM：outer 假边不读取 inner，三条边只调用实际选中闭包，另两个来源照原次序早释；衍生 native 四路的 12 次分配各释放一次。 另一个 196 B 原样拥有式条件闭包已迁移（`7710a6f5` / `3fcec3b1`）：两布局验证选中根实际移入对应环境字段 0，`f → g` 后调用与析构均使用同一物理环境，选中根只随环境递归释放，双分支 native 各分配一次释放。 原样 333 B 条件替换（`44edf47b` / `97ed1aa7`）也已迁移：实际调用旧闭包、取得新环境、再释放旧环境及来源，最终调用同一选中新环境；两布局经 SSA/LLVM，真假 native 共六次分配各释放一次。

`previous` 快照原样双布局已定位：`pick` 真臂共享借用原环境，假臂实际移动旧环境；普通检查在合流后仍为 `previous` 保留两个子捕获来源，正常返回只结束包装闭包对 `previous` 的借用。必须先证明逐臂移交或结束实际子环境、再释放其来源，不能仅以 CallableView 或作用域外合流替代。单一不可变具体来源的前置在本地 `3ee14f17` 已通过双布局 SSA/LLVM 与 Mac 原生：在调用方从实际 `previous` 生成经验证的 CallableView；先释放包装环境，再结束真实父借用，后释放 `previous` 与 List。未获实际凭据的可变近例仍拒绝，不覆盖两次选择的原 `previous` 旧见证，也不改变 ABI 或 verifier。较近的单具体来源加 `pick` 对照实测：两布局严格前端通过，但真臂分支退出记录 `previous→xs`、假臂也记录 `xs` 的提前清理；末次 `f()` 只有 `f`。无公开 move delivery，普通 SSA 在原 `xs` 捕获处仍拒绝，未发原生。随后本地 `f5d54117` 对单具体来源的两臂用实际逐臂 take 与 cleanup ordinal 发布同一凭据；两布局严格前端、普通 SSA/LLVM、Mac 原生真假均过。只有包装臂建立视图，依次释放 wrapper、结束父借用，再释放 prior 和 List；直传臂无视图，直接调用并释放原闭包，原 List 各一次。可变 prior 不发凭据；两选择的原源码四路已在两种布局通过严格前端，普通 lowering 在 wrapper 捕获 `previous`（246–254）时拒绝：现有捕获布局需要一个唯一具体闭包。首个选择的两臂还须分别认领实际捕获根，再形成各自的 wrapper 布局；`e0e14c1f` 提取收尾后，本地 `6063a987` 已在默认 Unit 两布局对原源码验证整程序 SSA/LLVM；四种原生组合中仅包装臂建 view，八个 List 各释放一次。原 293 字节用例的双布局 SSA 逐臂追踪实际入口参数、捕获 loan 与末次 Drop 的同一 owner；未选 List 仅于首次选择退出清理，第二个选择只在该具体前置环境建立后读。已仅退役对应旧见证，未改变其余分支用例。

D10-01／02 另复核六个原本要求 Single 整体延后的环境运输用例。历史严格 MemoryDocument 与
Rooted 前端中，共享捕获的一个原用例在 `xs`（闭包内借用处）报 L0164，不发布迭代、drop
或 loan；后续普通接入见同一共享捕获一行。D10-01 的独立 253 B 原样 `loop_phi_layout_uses_distinct_statement_sources_before_body_choices` 原先报 L0164，现由[原样普通 Unit SSA 回归](../../crates/lang-codegen/src/ssa/unit_lower/orchestrate/finite_owned_route.rs) 在两种布局覆盖（`894990a2`、`52bbce1a`）：首轮及两种续轮都把实际新闭包和对应子借用送入各自的循环头； 耗尽结束同一 provider，再调用并释放该边携带的闭包，不重读选择器。原样及可观察近邻验证了 Mac 原生释放与末轮选择； [CLI](../../crates/lang-cli/tests/project_cli/finite_owned_loop.rs)和 [LSP](../../crates/lang-lsp/src/unit_session/tests/finite_owned_loop.rs) 另经真实标准源引导验证，重复候选仍拒绝。仅移除此旧见证。 同一历史批次的其它原样及替代证据如下：

| 原测试位置 | 具体形状 | 当前卡点 |
|---|---|---|
| [nested_instance_replay.rs](../../crates/lang-frontend/tests/ownership_iteration/nested_instance_replay.rs) | 具体 lambda 与 opaque 参数混用 | `own cb: move () -> Unit`，与 owned callable Value 参数 ABI 另算 |
| [原样默认 SSA/LLVM 与 Mac 原生](../../crates/lang-codegen/src/ssa/unit_lower/closure/mixed_owned_wrapper/break_tests.rs) | 具体 lambda 与函数返回的 callable 混用 | 461 B 原样已迁移；零轮保留薄 `f`，首轮 Break 两臂各把选中包装经实际 `next → f` 传出。先结束 provider，再调用／析构同一物理 holder；无回边或共同 callable phi。两布局的原样驱动及可观察近邻验证选中／未选 List 各唯一释放，额外末次调用仍拒绝。仅移除该旧延后见证，保留 opaque 参数用例 |
| [recursive_capture_graph.rs](../../crates/lang-frontend/tests/ownership_iteration/recursive_capture_graph.rs) | 同一个 owner 分别进入互斥的两条父环境路径 | 捕获 `base` |
| 同上 | 同一 lambda 的两次动态形成经两条父环境路径共存 | 捕获 `first` |
| [459 B 原样普通 Unit 回归](../../crates/lang-codegen/src/ssa/unit_lower/closure/rotating_outer/checked_shared/tests.rs) | 同一共享捕获经两条父环境路径共存 | 原样旧延后见证已退役。两布局的实际 SSA 验证同一形成点的两代闭包与各自的共享子借用经回边传递，按顺序移入外层字段，且不会在独立第二 provider 结束前调用或退役外层。仅交换稳态边上的两个同类型子借用即被 verifier 拒绝。0/1/2/5 轮 Mac 原生验证仅释放实际拥有的 List 一次，非零轮在外层析构后释放原 List，两个借用的 provider 缓冲区均不释放。 |
| [原样严格 Unit 见证](../../crates/lang-frontend/src/ownership_checking/compilation_unit/formed_tests/read_only_environment.rs) | 原工厂／字面选择后从 enclosing 只读环境二次 move | 原样双布局 L0138，旧见证已退役；[合法近邻](../../crates/lang-codegen/src/ssa/guarded_capture_unit_retirement_tests/mixed_callable_two_fields.rs)只借父槽，真实工厂返回的薄指针与字面指针按实际条件进入同一物理父槽，跨空体 provider 后结束子借用 |

历史五项 SSA 当时均为 `UnsupportedNode`；已迁移的原样以各自新证据为准。前端通过不代表
环境运输等价，也不能把不同卡点合成一个放行条件。该历史批次中的替代覆盖按各原例另记；尚未证明的旧见证保留。迁移前需在
实际运行边上核对父子环境、互斥条件与同一源码 lambda 的不同实例，不把上述拒绝冻结为新正例。

D10-01 区分两个没有条件 RHS 的替换原例。原样 230 B
`loop_phi_entry_writes_actual_owner_and_initializes_absent_origins` 已进入本地普通 Unit：
[默认 SSA 回归](../../crates/lang-codegen/src/ssa/unit_lower/closure/rotating_outer/checked_shared/tests/direct_shared/structure.rs) 验证零轮只交付原 `xs` 闭包、初轮形成 `ys` 后结束旧借用和释放 `xs`，实际稳态边成对传递新闭包及其子借用，耗尽后调用并析构同一选中实例。
双布局 macOS 原生在默认栈验零、一、三轮：两份实际 List 各释放一次，零轮顺序 `ys → xs`、非零为 `xs → ys`；独立源码真实错误仍否决产物，E2 跨源借用区及普通近邻共存。
已单独退役该原样旧见证。随后迁移了原样 259 B 的 `skipped_outer_branch_does_not_read_uninitialized_loop_phi_selectors`：
[普通 Refine 回归](../../crates/lang-codegen/src/ssa/unit_lower/closure/rotating_outer/checked_shared/tests/direct_shared/structure/skipped.rs) 在两布局验证假分支不初始化迭代器或其借用，仍调用并析构原 `xs` 闭包，真分支才取得 provider 借用。Mac 原生以同一非空迭代输入验证假分支按 `ys → xs`、真分支按 `xs → ys` 各释放两份 List 一次。
该次旧测试目标重新编译并列举，确认仅移除外层跳过见证。
[普通 Continue 回归](../../crates/lang-codegen/src/ssa/unit_lower/closure/rotating_outer/checked_shared/tests/direct_shared/structure/continued.rs)
核对实际首轮和续轮跳转：只结束本轮元素，携带同一个新闭包及子借用、存活的 provider 和游标到同一头块；零轮与非零轮终端各使用确切选中的实例。Mac 原生以空输入和三个值验证两份 List 各释放一次，额外语句和独立源码错误仍拒绝。[普通 Break 和原样 fallthrough 回归](../../crates/lang-codegen/src/ssa/unit_lower/closure/rotating_outer/checked_shared/tests/direct_shared/structure/broken.rs)核对同一替换实例：Break 在实际跳转处结束元素与 provider、直接交付终端而不构造回边；fallthrough 携带新闭包和借用到实际循环头。Mac 原生验证 Break 零轮与进入路径两份 List 各释放一次。同一旧复合测试的三个源码变体已由上述回归逐一接管。仅移除旧测试和空模块；旧测试目标重新编译并列举，共 86 项（未执行），清单差异只有该复合见证。
此验证不开放任意条件、其他绑定形态或跳转，不将前端一次静态转移当作动态闭包身份。

旧见证 `nested_phi_instance_path_uses_original_capture_position` 的原样 361 B 的循环局部 `xs` 已在严格 Unit 两布局均报 L0135；移入字段 1 不延长其寿命。
345 B 合法近邻将 `xs` 改为外层 `own` 形参。[普通 Unit 应用回归](../../crates/lang-codegen/src/ssa/unit_lower/closure/scoped_nested_callable.rs)现已接通实际 `main → run → reader`。两布局的 SSA 核对 Copy 标记位于字段 0、真实子闭包移入字段 1，首轮和续轮分别携带实际包装及独立借用，旧包装仅在新包装形成后退役，终端使用同一选中包装。实际 Mac 原生验证分别核对零轮只释放原根及两轮时旧包装析构、实际 reader 返回、末次包装析构、原根释放、调用者释放 provider 的顺序；每个实际分配只释放一次。额外副作用和独立源码错误继续拒绝。Linux 未验证。[361 B 原样 Unit 回归](../../crates/lang-frontend/src/ownership_checking/compilation_unit/formed_tests/iteration_local_replay.rs)保留原诊断，合法近邻覆盖物理字段／回边。仅退役旧见证及其独用模块；集成目标清单 82 → 81，未执行测试。


退役前曾保留 `loop_carried_conditional_closure_preserves_sources_on_break`。原样 215 B 在严格 Unit 两布局仅报 L0164，未发布运行时事实。隔离同次观测中，真臂实际返回选中闭包，旧薄 `f` 尚在；普通分支清理却同时释放两根 List，包括该闭包仍借用的 `xs`。该早期隔离观测尚未得到选中的 Break 或终端事实。
验收需要在两个真实前驱中分别携带所选 RHS 的闭包和根借用，经实际赋值、Break 的元素及 provider 清理到同一选中实例的终端；零轮不读取新闭包。不可以合流后的同一个 `f` 代替所选实例，也不组合已有单根 Break 与双根落底证据来退役该用例。
[原样普通应用回归](../../crates/lang-codegen/src/ssa/unit_lower/orchestrate/conditional_break_intake.rs)现已实现上述对应关系。两布局由真实入口调度原 reader；SSA 的实际闭包、子借用与根身份随 Break 保留，提前释放根的变异被 verifier 拒绝。Mac 原生分别验证零轮、真臂、假臂，每路两份 List 各释放一次；真臂和零轮为 `ys → xs`，假臂为 `xs → ys`。额外语句、错误的源码身份或无关源码真实诊断不准入。字节一致的旧见证已单独退役；只列出集成目标测试，86 → 85，唯一删除项即旧 Break 测试，未重新执行测试。当时相邻的落底和 Continue 保留。其后，[210 B 原样普通 Refine](../../crates/lang-codegen/src/ssa/unit_lower/orchestrate/finite_owned_route.rs) 在两布局核对了实际首轮及续轮的选中闭包和子借用，验证自然耗尽后终端使用同一实例、不重新选择。移除且仅移除旧落底测试，集成目标清单 85 → 84，未执行其余测试；210 B 未运行原生测试。[218 B 原样普通 Continue 应用回归](../../crates/lang-codegen/src/ssa/unit_lower/orchestrate/finite_owned_route.rs)在两布局核对实际六条回边：原跳转仅结束元素，推进游标并把存活的同一 provider 和新选中的闭包／子借用送入相应头块。实际 main 经普通调度到同一 reader；Mac 原生零轮及两种末次选择的两轮用例均各释放两份 List，额外语句和独立源码诊断拒绝；未验证 Linux。使用同一测试产物复核本次受影响的自然退出 SSA 断言。退役仅删除等价的旧 Continue 用例及其唯一私有 helper，清单 84 → 83，未执行其余测试。 [209 B 两轮替换原样验证](../../crates/lang-codegen/src/ssa/unit_lower/orchestrate/finite_owned_route/replacement_edges.rs)在两布局逐条追溯六条真实回边，核对实际背靠的是原始 xs 或 ys、先完成新闭包和子借用再退役旧 holder，并区分终端的先后释放。等价旧用例及专用重放代码退役，清单 83 → 82，未执行其余测试，未原生运行该 209 B。可空同级见证保留。

D10-01 的有限拥有式捕获图正例已迁移：[原样 170 B 的独立双布局 SSA 见证](../../crates/lang-codegen/src/ssa/refine/build/container_for/first_borrowed_rebind/owned_nested_loop/prior_thin/tests.rs)（`85bb2546`）
核对三个不同的薄函数目标和唯一的具体闭包布局：捕获字段 0 拥有实际 g，且实际 thunk 只经该字段的 Shared loan 和 CallableView 调用 g。
已有回边见证逐边验证首轮取入口 g、续轮取上轮重置 g、独立活跃 g 与拥有式 f 不共享槽；真实拥有值与类型化边参数取代旧 selector／清槽表，不推广到递归或共享借用实例。
外层 Borrow 元素变体 `loop_phi_layout_does_not_own_a_borrowed_outer_element_capture` 已单独迁移。[原样 Unit 测试](../../crates/lang-codegen/src/ssa/refine/build/container_for/first_borrowed_rebind/native_roles.rs) 在两种布局的默认 SSA 中沿实际入边验证：首轮和继续轮的捕获均借用入口 `xs` 投影出的外层元素，不是内层 `flags`，且无该元素的独立 owner 或 Drop。
零轮只调用并释放原薄闭包；非零轮在真实回边成对传递各轮的新闭包和子借用，调用并退役选中闭包后才结束外层元素。原样默认 LLVM 与补充输出的 0/1/3 轮双 donor macOS 原生验证覆盖此形态，不推广到上文任意跨轮 owned 来源。 独立的 [440 B 拥有式包装原样](../../crates/lang-codegen/src/ssa/unit_lower/closure/rotating_outer/tests.rs) 已迁移：两布局追踪实际薄指针入口、首轮前代移交，以及稳态回边和耗尽将两个不同具体 List 实例沿各自拥有闭包存入外层槽 0（当代）／1（前代）。耗尽后仅调用并析构同一实际外层；LLVM 递归 drop glue 先字段 1 再字段 0，分别释放自身 List。0/1/3 轮实物验收沿用 `5906b5c6`，不重复原生；其它 formed capture 旧测试仍保留。 原 `same_lambda_parent_paths_defer_until_instance_transport` 的 488 B 输入已由严格 Unit 与真实 SSA 取代：实际 0/1/多轮仍分别验证字段 0/1 持有当代和前代，两具体代际由真实回边传递而非共享 lambda ID；第一个 provider 结束才进入独立空循环，第二个结束才调用及释放相同外层。原防线不再要求该输入 defer；同文件独立的 459 B 共享 loan 实例见证也已单独迁移，见上表。 其中 `nested_phi_instance_path_uses_original_capture_position` 的 361 B 原样已补双布局 L0135（本轮 `xs` 转经借用子闭包越界，无可验证产物）；合法拥有式近邻（`7a56df4a`）验证明确的 Copy 字段 0、拥有式子闭包字段 1、真实回边及字段 1→子字段 0 的递归析构。`1a46f8f8` 的合法共享近邻已验证固定字段 1 的同一借用闭包跨实际回边，末次调用退役后唯一释放原 `xs`；跨轮可变替换已由上文的普通应用回归补齐；原 361 B 旧见证已按上文对照退役。
旧 `phi_layout.rs` 仅移除这一个见证，同模块其它合同不变。 [原样嵌套重放](../../crates/lang-frontend/tests/ownership_iteration/nested_instance_replay.rs)的落底（199 B）、continue（207 B）、break（204 B）均以双布局 L0135 拒绝轮内 `xs` 借用逃逸，无可验证 Unit。只把 g 改为拥有式的[合法近邻](../../crates/lang-codegen/src/ssa/refine/build/container_for/first_borrowed_rebind/owned_nested_loop/tests.rs)在双布局真实 SSA 中验证分离的零轮薄 f、落底／continue 的物理回边与稳态前代退役、break 无回边且退出时结束 provider；三者最终调用并退役各自的实际 f。旧非法借用的 last-loan 重放不作为合法拥有式行为；同文件两项 opaque 见证保留。 另移除仅含一项旧见证的 `capture_owner_identity.rs`：同一 386 B 原样在[严格 Unit](../../crates/lang-frontend/src/ownership_checking/compilation_unit/formed_tests/iteration_local_replay.rs)双布局报 L0135；[合法拥有式对照](../../crates/lang-codegen/src/ssa/refine/build/container_for/first_borrowed_rebind/prior_current/tests.rs)验证零轮无 List 环境，前代／当代分别持有不同 List，并随实际 g／f 调用后的各自释放退役。

D10-02 已批量退役三个不合法的旧接收见证：拥有 List 的只读及消费后代原样来自
原 `enclosing_owned_captures.rs`；捕获外臂的薄闭包原样来自
原 `enclosing_leaf_snapshots.rs`（现已移除空模块）。
在普通调用中从父环境将 `base` 再 move 给子环境，违反 [ADR-0009](../adr/accepted/0009-concrete-closure-internal-abi.md#llvm-表示与调用) 的只读环境合同；无捕获的薄指针仍为 MoveOnly。
[原样双布局测试](../../crates/lang-frontend/src/ownership_checking/compilation_unit/formed_tests/read_only_environment.rs)
在真实内层 `base` 引用上报 L0138 并标出原拥有声明；消费版另在 `take(xs)` 的 `xs` 上报 L0133。
三个原样均不发布析构、迭代、交付或可验证所有权产物。这是更正旧误接收，不把旧 slot、
instance address 或 snapshot 断言简化成前端成功，也不承诺额外 SSA 能力。合法只读与新拥有局部对照、独立 opaque/跨轮见证仍保留。最后一个 288 B 拥有父 List 的旧 entry/exhaustion 用例亦已退役：原样双布局 L0138 标出真正的 `own xs`，不发布可用产物；[合法对照](../../crates/lang-codegen/src/ssa/guarded_capture_unit_retirement_tests/enclosing_list_loop.rs)中父环境唯一拥有入口 List，子环境借用同一字段；真实循环耗尽后，调用并析构同一子环境，随后才结束父字段借用。未重复原生验收或保留非法的父槽移出模拟。
[formation-choice 单独迁移](../../crates/lang-codegen/src/ssa/guarded_capture_unit_retirement_tests/mixed_callable_sister.rs)：202 B 原样两布局在内层 `base` 报 L0138、标出原拥有声明，不发布可用产物。
合法对照保留形成时的选择：实际入口条件的两臂分别把原 leaf 地址交给外层唯一拥有槽；子闭包从同一父槽借用，不再读取 flag，销毁后才结束父字段借用。
重复两种原生选择已验证各次调用相互独立；这不认可从只读父槽再 move 或将其旧回放快照等同于合法借用。
另外两条 186/233 B 薄字段循环原样同样报 L0138、无可用产物；[合法一槽/两槽对照](../../crates/lang-codegen/src/ssa/guarded_capture_unit_retirement_tests/mixed_callable_two_fields.rs) 验证各原薄地址进入不同父槽，经同一空体 List 循环后调用并销毁子闭包，再逐一结束对应父字段借用。另退 226 B 条件薄字段空循环：原样 L0138；合法双布局按真实 flag 边传入选中薄地址并保留至循环后的子调用，原生输出 left/right。另退同测试的 236/233 B 独立 Continue/Break 见证：原样 L0138；合法同循环双布局 SSA 追到实际回边/退出、元素借用结束、provider 和原临时 List 按身份清理、保留原选中地址至子调用。opaque 与其它迭代见证保留。

D10-02 已迁移同轮使用的直线原例 `moved_closure_with_iteration_capture_can_finish_in_the_same_body`。
[同源 Unit 测试](../../crates/lang-codegen/src/ssa/guarded_capture_unit_retirement_tests/mutable_iteration.rs)
用不同 SSA slot 表示已结束的薄指针和本轮真正调用的闭包；验证当前元素 `n`、内层 `g`、外层
`f()` 的实际身份，调用返回后先析构外层环境、结束元素的子借用，再结束本轮元素，之后才退出。
零轮、非空两条原生路径验证未凭空创建环境、分配只释放一次。不放开 `continue`、后续使用或条件布局。
旧 Single 对应直线测试已删除，50 项定向后端及 134 项前端测试通过。

D10-02 已迁移同轮条件原例 `nested_iteration_capture_cleanup_keeps_the_selected_branch_guard`。
旧 Single 源码与[严格 Unit 所有权测试](../../crates/lang-frontend/src/ownership_checking/compilation_unit/dataflow/guarded_capture_incoming.rs)
及[默认 Unit 后端结构测试](../../crates/lang-codegen/src/ssa/guarded_capture_unit_retirement_tests/mutable_iteration.rs)
逐字节一致。MemoryDocument 与 Rooted 的严格 Unit 均验证：只有选中的捕获臂持有当前元素 `n` 的
共享子借用，只在正常 `f()` CallReturn 唯一结束；空臂不产生子借用，`break` 不会重复结束它。
守卫凭据来自真实入边、checker 删除动作及 planner 的分支清理，不把可能活跃的合流借用当成无条件结束。

两种布局均已走默认 Refine、完整 SSA 验证和 LLVM 生成。原条件只求值一次；两臂使用各自的具体闭包和
同源 thunk，调用后各清理一次，合流不携带 callable 或子借用，再依次结束当前元素及 provider。
补充输出观测的衍生 native 源通过零轮、空捕获臂、捕获臂；两次非空列表分配各释放一次。
native 源不是逐字旧源码，逐字等价由双布局的前端及 SSA/LLVM 对照验证。
额外调用、`continue` 和非当前元素的捕获均未获得该凭据；不扩大到跨轮或活跃闭包合流，也不改 closure ABI。
旧 Single 对应测试模块已删除，其他条件、嵌套或退役阻塞见证继续保留。

同片直线近邻 `var f = {}; f = ({ read(xs) }); f()` 已走默认 Refine；
[原借用 List 的释放与旧薄指针身份](borrowed-closure-escape.md#单轮迭代中替换闭包)有实际 SSA/native 证据，
但它原本就不依赖旧入口，不冲减上面的旧测试数。
[两条分支捕获同一个 List 的原例](borrowed-closure-escape.md#同一来源不等于同一个闭包实例)
另需跨循环保留各自具体环境，不能由这两个直线正例销账。

D10-02 的原样 `owned_nested_capture_facts_keep_the_moved_slot_identity` 与
`non_loop_enclosing_capture_keeps_known_and_opaque_drops` 已退役（`db0114aa`、
`49352c7f`）。按 [closure ABI](../adr/accepted/0009-concrete-closure-internal-abi.md#llvm-表示与调用)，
普通调用不移交环境；在调用内部将当前只读环境槽再次 move，双 Unit 布局按原位置报
L0138，且无可用的所有权产物。合法对照分别证明从外槽重借、或在各自控制臂内直接调用，
验证实际选中来源与唯一释放（`10d1e4ed`、`cd5cee95`、`2ee56d65`）。不能把这些对照
延伸为对 prior/current 跨轮实例的证明；独立的跨轮见证仍保留。

已迁移原 `loop_phi_layout_keeps_owned_root_in_elvis_null_rhs`：双 Unit 前端证明
`read(x)` 借用原参数且回边不释放；Refine Verifier 对照实际 wrapper 从入口运输到 header、
body、backedge 与 exhaustion，跳过循环时单独结束原 wrapper。非空边只 take 原 payload，
与 fallback 结果汇入同一 SSA owner 后唯一释放。macOS native 覆盖非空、空且跳过、
空列表零轮和空且多轮，共五个实际 allocation 各释放一次；旧 Single phi 见证由当前
Unit 实际边和原借用、清理证明接替。适用于 sole owned nullable 参数的第一条且唯一
`val` 初始化、普通非泛型非 Resource class 与同结果类型 `if/else` RHS；不是任意 nullable
operand 或多 owner CFG 准入。

D10-02 的逗号 `when` 原 265 字节用例已迁移到 [普通 Unit SSA 测试](../../crates/lang-codegen/src/ssa/refine/build/comma_when.rs)。
两布局沿实际 CFG 和入口借用核对首项命中时不读 `gate`，仅首项未命中时读取实际后一 selector。
三个继续路径从实际 `ClosureConstruct` 的共享 loan 追到相同入口 `xs`／`ys`／`xs`；
逐臂验证真实 `g()` 调同一物理闭包，先清理闭包，再唯一释放其捕获根，未选根仅在早期清理。
此前默认原生对照已核四动态输入与实际分配唯一释放；本次仅重验新的 SSA 身份断言并退役此一个旧见证。

E2-01 的具名分支切片已进入本地候选 `1d71f538`。普通 Unit 只接受带完整真实证据的形状：
同一个来源借用跨两个正常继续的分支，在合流后的唯一最后一次 `observe` 结束 Range，再移动
原列表。实际 SSA 顺序为 `observe → EndRange → Move`；标准库和应用交换输入顺序的两次
macOS 原生执行各只释放一次原列表。提前移动、错根、分支内改写或提前退出不获准入；直接
Range 循环的 `continue` 不在本片。凭据每个 Unit 只索引一次，8/16 个真实函数的用例验证
各表访问量最多翻倍，无候选时不读事实表。一个分支裸 `return`、另一个继续到最后一次 `observe` 再移动原列表的窄切片已进入本地普通路径（`dbcba6c5`）。两种布局、两臂互换均通过前端、SSA/LLVM 与 macOS native：提前路径不调用 observer 或 consumer，唯一释放原列表；正常路径把存活的原列表交给 consumer，之后唯一释放。额外语句和提前移动仍不准入，无实验开关或新 ABI。 本地 `3e29a31f` 进一步支持真臂先移动独立的局部 `List<Int>` 再裸 `return`：真边先移交这份独立列表，再结束 Range 并释放实际 backing；假边只在其自身出口释放未移交的独立列表，随后 `observe → RangeEnd → consume(backing)`。两布局 SSA/LLVM 和 macOS 原生验证四个原始分配各释放一次；同根和额外语句仍拒绝。 本地 `ddba1d4c` 的双具名窄形已通过普通入口：同一早退点先结束右、左 Range 及各自来源，再释放两个不同根；继续边各自在真实读取后结束对应 Range，随后移交两份列表。两布局 SSA/LLVM 与 macOS 原生验证释放身份 `[1,0,2,3]` 各一次；同根、早移实际借用根及交换读取或移交顺序仍拒绝。 本地 `ba73ca55` 补齐右根为实际 `own List<Int>` 入口参数、左根仍为局部列表的同一窄形：早退仍先结束右、左借用，析构则先局部后入口；继续边移交实际原值。双布局 SSA/LLVM、macOS 原生核对四个分配按 `[1,0,3,2]` 各释放一次；该旧形态的 Borrow 参数、同根和 `own` 条件仍拒绝。本地 `6eb1f98f` 仅增补同一局部共享 List 上的标准库互补 `take(xs,n)`／`drop(xs,n)`，要求同一已形成的不可变具名 Int 计数。真边先结束两份独立 Range 与实际来源，再唯一析构原 List；继续边各在真实读取后结束，最终只移交原 List 一次。无 feature 的普通前端、SSA/LLVM 与两布局 macOS 原生回归 6/6；同操作、不同计数形式、提前移动及其他未证明形态不准入。 本地 `cb553e1b` 接纳[已形成具名父 Range 的分支局部派生](../../crates/lang-codegen/src/ssa/range_lowering_tests/local_control_derived_branch.rs)：只在真臂同步读取由同一标准库 `take` 派生的子描述符，子 Range 在该调用后、合流前结束；假臂直接读取父 Range，父 Range 在合流后的同一 observer 完成后结束。原 List 仅由接收所有权的调用方参数析构，不在 caller 重复释放。无 feature 定向 2/2，两种文件布局验证真实 SSA、LLVM 与 macOS 原生分配身份 `[0,1]`；错 backing 或在真臂追加第二次读取仍拒绝。 本地 `33a4f62f` 另外接纳真臂相邻的 `borrow val child=take(part,1);read(child)`：两条具名绑定持有独立实际来源，子借用在真臂块退出结束、父借用在合流后的外层块退出结束，假臂不形成子绑定。仅限函数体直接包含的词法块；错 backing、重复读取及不相邻仍拒绝。具名与临时两类无 feature 定向 4/4，均在两布局验证 SSA/LLVM 与原生唯一释放。 本地 `deeb3559` 接纳[具名 Range 迭代内两臂同步共享读取](../../crates/lang-codegen/src/ssa/range_lowering_tests/named_range_loop_observers.rs)：实际两臂进入同一回边，只结束本轮元素；耗尽只结束 provider 及其来源借用，命名 Range 保留到循环后读取完成，再移交原 List。两布局零／两轮 SSA/LLVM 和原生唯一释放验证；计算条件或不同 observer 仍拒绝。相关无 feature 定向 18/18。 本地 `e020fd3e` 接纳[两独立根经两条正常臂合流](../../crates/lang-codegen/src/ssa/range_lowering_tests/local_control_continuing_pair.rs)：两臂只读第一条 Range，第二条首次读取位于真实共同后继；词法块退出先结束第二条及其来源，再结束第一条及其来源，块外按原顺序各移交一个 List。两布局原样及 SSA/LLVM、原生物理释放 `[0,1,2,3]` 的无 feature 测试 2/2；换臂内观察根、换末尾读取顺序或换拥有移交顺序仍拒绝。

E2-01 的独立覆盖：旧 `spare` 未被读取时，本地 `49bd994a` 已在 Rooted 与 MemoryDocument 验证普通 SSA/LLVM。
旧值仅在声明后析构一次；两臂各生成新值，合流后读取并移交选中值，Range 结束后才移动原 backing。
若两臂 RHS 都经同步 Shared 实参读取仍存活的同一旧 `spare`，是另一个合同。MemoryDocument 词法块
探针已实测前端在各自 CallReturn 结束实参借用、随后在各自 RHS 后析构原值；普通 lowering 对整个 `if`
返回 `UnsupportedNode`，未生成 SSA/LLVM。后续需可复用的词法分支凭据，绑定各臂借用结束、
同一旧值的实际析构和共同退出；不借用前一用例的声明后析构凭据，也不放宽一般 last-use。

内部候选接口（未启用）：仅在真实词法块正常退出并按子→父结束借用时，记录同一 Planner frame 的下一条直接语句；
仅匹配该语句已解析的同步拥有式实参、实际移出的同一原值，以及该语句本身正常完成。额外语句、嵌套、
终止、跨源码、换根、更新后同名的值、重复移出均使凭据失效；不以源码次序或扁平 Move 事实补证。
现有嵌套 Range 路径携带预选的末尾操作数，不见证该直接语句正常完成；双 Range 的两条后缀移交也属不同合同。
所以暂不改旧路径；有实际消费者后才在 Planner 内落地，不新增公开类型或放宽 ABI。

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

规格与例外以 [SPEC-0341](../specs/active/0341-shared-lowering-core.md)、
[同步 Borrow 实参](synchronous-borrow-result-arguments.md) 和 [E3 当前对账](ownership-refinement-status.md)
为准。本清单不重复追踪已闭合的性能切片、纯命名清理或已明确不属于当前 Phase 的能力。

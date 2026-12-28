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
| D10-03 | 旧 Single 测试 oracle 与实例级清理见证暂留 | 截至下文固定 main `a958b736`，`check_types`、`check_ownership` 都仅为 `#[cfg(test)] pub(crate)`，已不属于生产公开入口；同样不应把测试专用 `ssa::lower_frontend` 当生产 lowering。单文件公开 `resolve_names`、最终类型准入 `complete_file_types` 与其返回类型已退出生产公开面；Unit 仍复用 crate 内逐文件名称解析。旧实例地址／槽位断言仍由 [crate 单测](../../crates/lang-frontend/src/ownership_checking/legacy_map_replacement_tests.rs) 独立覆盖；共享闭包测试 harness 与 [Map 集成矩阵](../../crates/lang-frontend/tests/map_closure_lifetime_matrix.rs) 使用 Unit。恢复 AST 不再是旧 API 阻塞。 | 保留原用例的实际动态环境之 formation／slot／end 身份，不用仅有清理顺序的 Unit 断言代替；按下文实际测试调用关系销账，最后移除无消费者的私有 oracle，共用实现另保留。 |
| E2-01 | 普通借用来源进入 Range carrier | 本地已打通固定直线的短期消费与显式 `borrow val`：普通应用可写 `observe(take(id(xs), 1))`，也可把同样的 `take` 结果绑定后使用。真实 `id` 的两级来源持续到消费或绑定结束；提前移动原 owner 仍拒绝。见 [内联 Range](synchronous-borrow-result-arguments.md#本地候选range-的内联借用来源)。 | 仅含同步标量借用调用并正常合流的两臂已有验收；直接 Range 的有限循环／退出及可信库的有限返回已分别本地验证，不能外推。早期对照在一臂只移动并重初始化独立的 `other` List、随后读取原 `backing` 的具名 Range，曾在读取后的 `consume(backing)` 报 L0135，未发布借用结束计划或进入 SSA。上例同时超出臂和尾部限制，各自独立拒绝。保留原尾部、让重初始化的 `other` 自然析构的有限形态已在本地 `41c9f1ee` 通过：真臂实际 Move 与重新初始化，取两条真实正常边和合流中的同一原 Shared 借用，之后按 `observe→RangeEnd→consume(backing)` 结束与移动。双布局 SSA/LLVM、Mac 原生双臂读取 7、五个实际分配各释放一次；直接移动或改写正在借用的原 List 仍拒绝。本地 `01e9b3c9` 进一步允许该固定形态末尾直接消费同一独立 `other` 一次，真实顺序为 `observe→RangeEnd→consume(backing)→consume(other)`；双布局和 Mac 原生验收真臂新值、假臂原值，各物理分配只释放一次。`699940d2` 对同一独立绑定允许两臂各自实际移动和重建：合流仍持有原 Range 借用，随后按同序移交；两布局和 Mac 原生验证两臂分别保留长度 3／4，六个分配各释放一次。任一分支移动实际 backing 仍报 L0135；其他尾部和控制流不开放。 两臂实际观察同一具名 Range、真臂随后直接 `continue` 的窄形也已本地接入普通 Refine。真实继续和自然回边只结束对应观察借用和本轮元素，不结束 Range 或原 List；耗尽后按原合同观察、结束 Range 再唯一移交。双布局零轮及两轮 SSA／LLVM／Mac 原生通过；计算条件、错观察、额外观察或其他跳转仍拒绝。 派生具名 Range 作为实际循环来源、在单一具名条件上裸 `break` 的窄形已通过普通 Refine：跳出只清理本层迭代；之后分别读取并结束实际子／父借用，再唯一移交原 List。双布局完整 SSA、LLVM 与 Mac 原生区分早退和耗尽；提前移动或分支额外副作用仍拒绝。 |
| E2-02 | 后序实参提前终止时的借用交接 | [List handoff](../../crates/lang-codegen/src/ssa/borrow_result_contract_tests/range_custody_leaf_reference.rs) 已验证直线与精确后序裸 return。单接收者前置见本地 `0bb2fc41`；[实际联合回归](../../crates/lang-codegen/src/ssa/loan_receipt_borrowed_tests.rs) 在普通入口验证导入的 Borrow Reader、独立局部 List、具名 Boolean 条件与单一裸 return：`reader.observe(id(xs), if (stop) { return } else 1)`。本地 `310b1e32` 的提前边依次结束 List child、List source、Reader child 后释放原 List，正常边才派发并移交同一 List；两边不结束继承的 Reader 借用。`c329b68d` 的 Shared Int 临时借用与 `73c2ca4d` 的同函数独立、不可变 Shared Int 入口参数（`else n`）都只在继续边形成标量子借用并首先结束；后者从实际入口 loan 重借、无临时复制，两边不结束继承的 Reader 或标量入口 loan。双布局 SSA/LLVM 与 macOS 原生均已有证据。 固定的同根互补 `take/drop` 后序裸 return 已通过普通 Unit 两布局 SSA／LLVM 与 Mac 原生；两条借用链终止后早退唯一释放，正常调用后唯一移交原 List。同操作和不同计数仍未开放。进一步支持同一已形成 List 的真实普通共享借用与由其返回借用派生的授权 Range 共同传参：早退不派发，先结束 Range 链再结束 List 链、唯一释放；正常实调一次且两链终止后唯一移交。两布局普通 Refine、SSA／LLVM、Mac 原生通过；错误提供者、错误移交、其他控制形态仍不由此准入。 同文件中的独立双 Range 与混合借用函数各自形成并核对真实凭据，不串用所有者或清理点。两布局实测各早退和正常路径的四个物理分配各释放一次；同文件错误移交或独立文件错误仍阻止发布整单元事实。 普通借用登记只索引当前源码新增的记录，仍核对调用与实参的完整来源；8／16 个实际源文件在两种输入顺序的计数是 16／32，所有正常借用结束保持原身份。前端普通接收者登记也按当前源新增记录索引，8／16 个实际文件的两种顺序同样为 16／32 次，并保留接收者和正常结束顺序。独立的借用区域索引也限制在当前源区间并保留全局下标；普通跨文件调用和接收者测试中，8／16 源文件的两张表各访问 8／16 条。以上均是访问计数，不是耗时基准；不改接收者激活或 Codegen 索引。 | 实测仍拒绝额外实参、Resource Reader、外来 List 来源，以及 Shared Int 的计算型或同型但不同来源的 else（L0164）；不外推其他接收者、实参或控制流。 |
| E3-01 | 普通 Unit Compatibility 函数体仍有生产消费者 | [E3 对账](ownership-refinement-status.md)：本地 `674f60ad` 已迁移单入口 Shared 根的普通直线序列（无参或单位置 Int 字面量／精确普通生产者），以及双活动根的无参序列加至多一个这种实参点；双布局 SSA／LLVM、Mac 原生顺序和外层每个 owner 唯一清理已核对。单根与双根的具名对照仍走 Compatibility；控制流、投影、多实参与求值清理的边界见上链，不能删除通用旧发射。固定非 Resource class 的 Map/Rc 先替换、非空臂两句先观察再清空（`46bb895d`）、同型无参 Owned 工厂覆盖（`c3eacec8`）与两个 Int 实参中精确两臂继续的构造（`0056255f`）已局部迁入 Refine。`7da6aa51` 另迁入清空后只按同一根新 nullable SSA 值判空、观察并输出的固定形态；分组判空或含额外工作仍保留原路由。同型 Owned 工厂的单个位置 Int 字面量，以及两个裸 Int 字面量之和不溢出的精确加法已接入普通 Refine；有调用、溢出和其他计算／有参工厂、旧双 `while(true) { return }` 构造前缀仍有 Compatibility 对照；分组具名 Boolean 且两臂 `break` 后继续的精确构造形态已由本地 `996900c3` 迁至普通 Refine（双布局 SSA/LLVM 与 Mac 原生通过），分组的提前返回对照不在本片范围；显式 deinit 同形前端仍 deferred。固定样例通过不代表整个兼容家族已无消费者。 | 无强制路由地对比原始混合源码的路由、SSA/LLVM 及必要的 native 行为；只有证明对应消费者消失才能删除旧函数体路径。共享类型、闭包、常量设施另行区分。 |

D10 在前一轮快照按 [ownership_iteration](../../crates/lang-frontend/tests/ownership_iteration.rs) 内直接或经
helper 调用旧 `checked()` 的命名测试清点为 **51 项 / 14 个模块**。一个测试可包含多个原源码变体；
这不含该目标内的 Unit-only 用例，也不等于全仓只剩这些旧入口调用。该批仍用 Single 类型和所有权检查保留原见证；名称阶段换为公开 Unit 路由，保留其真实局部符号身份，退役直线、同轮条件、立即调用、闭包实参前缀及条件别名、两层条件及拥有式移交和分支替换原例及下述旧误接收用例后，当时该集成目标 122 项测试全过。随后仅针对四项已有替代证据的旧误接收完成退役；`e62c9820` 的目标共 118 项（一次定向实测命中一项，其余 117 项未在该基线上重跑）。按 `1209128f` 的实际调用关系复核后，仍有 **47 项 / 14 个模块**直接或经 helper 使用该集成目标的旧 `checked()`；迁移下述原样循环入口的逐臂见证后，有 **46 项 / 14 个模块**；迁移原样同源拥有式耗尽见证后剩 **45 项 / 14 个模块**；随后迁移原样两次选择的闭包来源见证后剩 **44 项 / 14 个模块**；逗号 `when` 的原样用例迁移后移除空模块，余 **43 项 / 13 个模块**；迁移外层 Borrow 元素的原样嵌套替换见证后剩 **42 项 / 13 个模块**；迁移互斥递归拥有闭包的原样见证后剩 **41 项 / 13 个模块**；三条只读环境误接收退役后剩 **38 项 / 13 个模块**；再退役 formation-choice 与两条薄字段循环误接收后，随后退役条件薄字段空循环及独立的跳转见证，再退役同源兄弟闭包包装误接收及空模块，曾剩 **32 项 / 12 个模块**；再迁移原样递归拥有闭包根槽后，曾剩 **31 项 / 12 个模块**；原样前代／当代槽位见证迁移后，曾剩 **30 项 / 12 个模块**；再退役父拥有 List 的非法二次 move 及空模块后，曾剩 **29 项 / 11 个模块**；再迁移原样两代环境进入拥有式包装、随后跨独立第二 provider 的原样见证后，曾剩 **27 项 / 11 个模块**；再迁移原样分支来源经两级拥有式闭包跨轮的见证后，曾剩 **26 项 / 11 个模块**；再迁移同一 170 B 三条旧见证后，曾剩 **23 项 / 10 个模块**；再退役三个循环局部借用逃逸的旧重放见证后，曾剩 **20 项 / 10 个模块**；移除同一 386 B 原样的重复前代／当代来源见证后，曾剩 **19 项 / 9 个模块**；退役原样 263 B 工厂选择只读父槽误接收后，曾剩 **18 项 / 8 个模块**；迁移下述首轮 Break 混合拥有式闭包原样后曾剩 **17 项 / 8 个模块**；再迁移下述 253 B 命名 List provider 循环原样后，曾剩 **16 项 / 8 个模块**；再迁移下述 459 B 同一形成点共享捕获原样后，曾剩 **15 项 / 8 个模块**；再迁移下述 230 B 无条件共享闭包替换原样后，曾剩 **14 项 / 8 个模块**；随后迁移 259 B 外层跳过原样后曾剩 **13 项 / 8 个模块**；循环体完成的三种原样覆盖后退役旧复合见证及空模块，当时剩 **12 项 / 7 个模块**；退役条件闭包 Break 原样后曾剩 **11 项**；自然退出原样退役后曾剩 **10 项**；Continue 原样退役后曾剩 **9 项**；两轮替换原样退役后曾剩 **8 项**；字段 1 的嵌套捕获见证退役后曾剩 **7 项**；原样可空闭包跨轮见证退役后曾剩 **6 项**；提前返回的拥有式闭包实参见证退役后曾剩 **5 项**；直线和循环头不变的 opaque owning 见证相继迁移后，现剩 **3 项**使用该目标的旧 `checked()`（3 个测试模块及提供共享 helper 的根模块）。旧 Map 动态实例见证另在 crate 单测。12 不是全仓余量、独立缺陷数，也不等于逐项复验。原样 444 B 的两布局默认 SSA/LLVM（`f89f3be7`）及[独立 SSA 见证](../../crates/lang-codegen/src/ssa/refine/build/container_for/first_borrowed_rebind/owned_nested_loop/selected_list/tests.rs)（`b55bf95f`）以真实互斥分支的 List 合流列、g/f 拥有槽和回边取代旧三次 selector copy；后续 flag 不改变已存 owner，耗尽调用／释放同一 f 且不重读选择器。仅移除对应旧见证，未跑原生。170 B 双布局默认 SSA/LLVM（`98280cf3`）证明首轮捕获入口 g、续轮捕获上一轮实际重置的 g，分别在形成之后只退役旧 f 再重置 g，两个实际头参数独立运输；零轮和非零耗尽均先结束 provider，再处置尚独立的 g、调用并退役相应 f。薄地址无额外运行时析构，旧捕获槽与快照 ID 用实际拥有字段和边代替；保留同模块严格 Unit 漏重置 L0131 对照。D10-01、D10-02 的
本次旧源探针共 11 个原样变体：6 个停在所有权、5 个停在 SSA lowering，均未达 native；
这不是 11 个独立语言缺陷或剩余测试的全量复验。 D10-01 补证（本地 `df499bde`）：旧 `loop_phi_entry_keeps_conditional_capture_sources_separate` 原样在两种严格 Unit 布局中通过前端，捕获来源仍分别是 `xs` 和 `ys`；随后普通 SSA 均在完整条件初始化式 `if (flag) ({ read(xs) }) else ({ read(ys) })` 报 `UnsupportedNode`，尚未进入循环 lowering，也没有原生验证。相同初始化式的单次末尾 调用对照通过；现有路径在各臂内直接形成、调用及清理，不运输合流后的 callable。 原循环必须只选一次、只形成一次选定环境，在零轮或多轮后仍由最后一次调用使用它， 然后才清理其借用与来源。随后双布局的实际 drop 计划显示两条分支各自都在 `BranchExit` 释放 `xs` 和 `ys`，包括选中闭包仍借用的 List；末次 `CallReturn` 只有 `f`，回边与耗尽的 provider 清理正常。只阻止该分支所选 List 的早释仍不够：普通状态合流按前驱共有根取交集，会丢掉两条不同的选中根。须逐臂保存实际拥有者与借用，末次调用后消费对应记录；上述缺陷复现时 SSA 尚拒绝，未观测到原生错误。邻近的显式不可变 alias 形态已在本地 `550daf12` 打通：只读、丢弃元素的共享 Boolean List `for` 体内一次调用，循环外再末次调用；各臂只形成一次，循环耗尽结束 provider 借用，末次调用后才释放所选环境与来源。双布局默认 SSA/LLVM 和 Mac 原生零、一、三轮通过；循环体加第二条调用仍不放行。其后本地 `9e0594d4` 已打通原样无 alias 的 `var f`：须证明两个实际调用引用同一词法槽且没有重绑或逃逸，循环外最后一次调用才释放环境；原样双布局普通 SSA/LLVM 和相应 Mac 原生零、一、三轮均通过。独立定向 `original_invariant_header_preserves_both_guarded_capture_roots` 已双布局验证同一个实际选择器、互斥臂各唯一真实闭包和不同的来源拥有者，以及各自实际入头、回边保留的身份。仅退役该旧 phi 用例；邻近退出和跨轮换绑的见证保留，原生证据沿用前次，不重跑。另一合同 `phi_capture_slots_distinguish_same_source_in_alternative_lambdas` 在两个独立 `move` 环境捕获同一个 `xs`，循环体只写标记；原样双布局前端通过，默认 SSA 在完整初始化式（130–184）报 `UnsupportedNode`，未到循环或原生。不能以共享、不同根、体内调用的准入代替两臂拥有式槽身份。无循环、有显式 alias 的独立同源合同已在本地 `1d2739f5` 验收：真实两臂各自移交同一拥有者到不同环境，只有选中环境递归释放；双布局 SSA/LLVM 与 Mac 原生通过，缺少捕获或提前移动的负控不获凭据。随后本地 `39b050df` 已打通原样无 alias、只写标记的循环：两个实际拥有式槽一直保留到所选环境的末次调用。两布局 SSA/LLVM、对应原生真假零／三轮通过；若在循环内调用则仍不发布该凭据。[同源槽位迁移测试](../../crates/lang-codegen/src/ssa/guarded_capture_unit_retirement_tests/same_root_owned.rs) 在两布局追踪实际选择臂各自独立的闭包类型、thunk 与环境值，确认字段 0 都取自同一原入口拥有者。普通 provider 的实际耗尽边保留该环境，结束 provider 借用后调用并唯一析构同一环境。正式 LLVM drop glue 从各自环境字段 0 取出并释放该原拥有者，没有另行释放原具名变量。只移除 `phi_capture_slots_distinguish_same_source_in_alternative_lambdas`；相邻跨轮测试保留。结构验收未复跑已通过的衍生 native。递归拥有闭包的独立 290 B 原样已迁移：两布局默认且验证过的 SSA 在零轮只消费原薄指针；首轮与回边按同一实际头参数运输各自新建的 f，耗尽后调用并唯一析构同一 f。实际布局链仅由 f 的拥有槽 0 持有 g、再由 g 的拥有槽 0 持有本轮 xs；g 与 xs 无独立释放。旧布局的 absent selector 由真实零轮边绕过两个形成点和稳态头而保证。仅退役 `nested_phi_capture_drop_uses_the_root_layout_slot`，已有原生证据沿用 `2a80da3b`。

## 2026-12-23 固定主干复核：当前生产调用与退役证据边界

固定快照 `a958b736ba69e163a5ec6e0e1d0377d31f15bc37`（tree `d7f54546d7a8a085298a19d20a02e104861e1ab9`，#975）。
这一节由 Git 文件和静态调用关系核对，未运行 Cargo、语料 census、native 或 CI，也没有删除实现。
待合入 #977 的头 `074a94b5614d68ad604c0f624f615ae808b30dbd` 不计入本固定主干快照；本节不声称之后的 main 未变化。

### 生产、测试和共享职责不能按目录名合并销账

- [普通 Unit 编排](../../crates/lang-codegen/src/ssa/unit_lower/orchestrate.rs) 调用
  [PlannedBodyContext::emit](../../crates/lang-codegen/src/ssa/unit_lower/planned_body.rs)；该函数 187–225 行核定入口实体，322–687 行根据
  [CallableRoute](../../crates/lang-codegen/src/ssa/refine/route.rs) 走 Refine／OwnedNested 成功分支、或显式 Compatibility。
  689–892 行是仍存在的实际 per-family fallback，802 行构建 `UnitExpressionLowerer`，并消费普通所有权、cleanup 和 verified SSA 的既有合同。
  只有另一个直接构造点位于 [conditional.rs](../../crates/lang-codegen/src/ssa/unit_lower/control/conditional.rs) 771 行（536 行起的测试模块）。
  `legacy-no-refine-entry` 也保留观察标签；入口实体或 arity 不匹配会在实际 fallback 门禁拒绝，不能把它未经运行判定为零或删除其诊断路径。
- 历史 Single [check_types](../../crates/lang-frontend/src/type_checking/mod.rs) 与
  [check_ownership](../../crates/lang-frontend/src/ownership_checking/mod.rs) 的声明皆有 `#[cfg(test)]`。静态字符串扫描各有 22／52 行匹配（包括声明，不是测试数）；
  [ownership_iteration](../../crates/lang-frontend/tests/ownership_iteration.rs) 当前导入 Unit evidence，该目标目录无旧 `checked(`、`check_types(`、`check_ownership(` 文本调用。
  表下注的 51、47、46 项属于 11 月历史清点，不是当前仍需迁移的数量；测试中其他真实 oracle 仍须逐一对账。
- [ssa 模块登记](../../crates/lang-codegen/src/ssa/mod.rs) 将整个 `lower_frontend` 标为 `#[cfg(test)]`。它并非死模块：例如
  [borrow_result_boundary_tests](../../crates/lang-codegen/src/ssa/borrow_result_boundary_tests.rs) 读取 `map_iteration::conditional` 和 `successor::terminal`，
  [borrowed_container_lowering_tests](../../crates/lang-codegen/src/ssa/borrowed_container_lowering_tests.rs) 仍消费 `map_iteration`，
  [checked_integer_conversion_contract_tests](../../crates/lang-codegen/src/ssa/checked_integer_conversion_contract_tests.rs) 消费 `outer_borrowed_while`／`constant_presence`，
  [integer_range_contract_tests](../../crates/lang-codegen/src/ssa/integer_range_contract_tests.rs) 消费 `constant_presence`；共享测试 harness 与旧拒绝/结构见证都属于待审实际消费者。
  当前没有静态证据支持整模块立即删除。
- `unit_lower` 还含现行共用设施：Refine 的 [type_inputs](../../crates/lang-codegen/src/ssa/refine/type_inputs.rs) 直接消费 `UnitTypeLowering`，
  [alternative_owned_caller](../../crates/lang-codegen/src/ssa/refine/build/alternative_owned_caller.rs)、[mixed_owned_wrapper](../../crates/lang-codegen/src/ssa/refine/build/mixed_owned_wrapper.rs)、
  [previous_pick](../../crates/lang-codegen/src/ssa/refine/build/previous_pick.rs) 与 [mixed_break](../../crates/lang-codegen/src/ssa/refine/build/container_for/mixed_break.rs)
  使用 `unit_lower::closure` 的真实方案；`span_contains`、声明注册、类型规划、provider/preflight 同样须按消费者保留或最小迁址，不是新建第二套规则。

固定 Git blob 物理行盘点（`git ls-tree` + `git cat-file --batch`，按 `.splitlines()`，包含注释、空行和行内测试）如下。这是待审规模，不是待删除 LOC：

| 范围 | 文件 / 物理行 | 解释 |
|---|---:|---|
| `ssa/unit_lower.rs` + `ssa/unit_lower/**/*.rs` | 86 / 38,964 | 含现行共享、fallback 和测试 |
| 其中按名称匹配 `tests`／`*_tests`／`compatibility_census` 的路径 | 20 / 5,898 | 测试路径初筛，不含行内测试 |
| 其余 `unit_lower` 路径 | 66 / 33,066 | 混合生产及共用代码，不可全部删除 |
| `ssa/lower_frontend.rs` + `ssa/lower_frontend/**/*.rs` | 7 / 867 | 整个模块 test-only，仍有消费者 |
| 源文件直接声明或实现 `UnitExpressionLowerer`，排除测试命名路径 | 24 / 16,410 | 包含 `provider/borrow_result/legacy_binding.rs`，仅核心初筛，非完整传递闭包，也含实际共有函数 |
| 选定范围内命名测试路径提及 `compatibility`、`Compatibility`、`with_per_family` 或 `legacy_only` 的去重并集 | 50 / 32,428 | codegen SSA、codegen tests、CLI tests、frontend tests 的静态初筛，含已迁移保护测试；与上表有交集，不可相加 |

`closure` 模块物理行 12,184（测试命名路径 3,818），`orchestrate` 6,104（测试命名路径 1,385），
`type_lower` 1,018、`type_plan` 929；不能把这些仍有真实消费者的文件整批归为旧副本。
约 3.5 万行是混合实现的审计量级，不是确认可删的生产代码，也不是回归测试可删除量。

### 已存在的 route 证据入口与限制

[compatibility_census::census_conformance_ordinary_unit](../../crates/lang-codegen/src/ssa/unit_lower/compatibility_census.rs)
是明确 opt-in 的普通 Unit SSA census，不强制路由，不应恢复未经授权的 Project 观察桥。现有定向入口为：

`cargo test --locked -p lang-codegen --lib ssa::unit_lower::compatibility_census::census_conformance_ordinary_unit -- --ignored --exact --nocapture`

它遍历 `conformance/probes/*.ko` 和 `conformance/programs/*/main.ko`，逐个以单独 rooted Unit 源分析，非真实 Project 源集／入口。
输出 `frontend-rejected`、`no-unique-main`、`ssa-rejected`、`ssa-invalid`、`ssa-verified`；仅对实际 verifier 成功的案例统计
已记录实例 `refine`、`owned-nested`、`scoped-worker`、`compatibility`、`legacy-no-refine-entry` 与 `other-or-generated-instances`。
现有内部记录通过函数名及 span 起止建立归类，**不是 FunctionId**；未归类/生成函数单独统计，不得自动算 Refine。
测试总断言只要求至少一个 probe SSA 验证成功；它通过也不是全语料或全项目门禁通过。既有
[v1_delivery](../../crates/lang-codegen/src/ssa/unit_lower/compatibility_census/v1_delivery.rs)、
[first_class_range_when](../../crates/lang-codegen/src/ssa/unit_lower/compatibility_census/first_class_range_when.rs)、
[result_temporary_borrow](../../crates/lang-codegen/src/ssa/unit_lower/compatibility_census/result_temporary_borrow.rs) 为窄实际 Unit 见证。
应与 V1 Spec 的验收源、实际双入口行为与诊断证据分别对账，不能重复跑已保持相同来源的历史见证来虚报消缺。

### 2026-12-23 后续本地候选的实际残余路由（不计入上述 main 快照）

| 待销账项 | 快照及实际观察 | 后续工作 |
|---|---|---|
| 工厂返回 Array 后复制标量元素／从 Borrow 形参返回标量 | #977 的后续本地修复候选 `ffd13956`（尚非 main）定向运行 `ssa::unit_lower::compatibility_census::factory_array_formal_return::factory_int_array_element_and_formal_return_routes`；Rooted 和 MemoryDocument 两种真实 Unit 布局一致：element 为 Refine，formal 仍为 Compatibility（实例 `koven.f.d1`）。同候选 P2 原生行为对照 `numeric_iteration::factory_int_array_return_copies_element_or_borrow_formal` 已通过；行为正确并不等于旧路由退役。 | 仅迁移实际仍进 Compatibility 的 formal 形态，保留原源、行为 oracle 与 element 的已证实 Refine 对照。待对应开发线定位根因、提交窄修复，并用同源两布局实际路由及原生验收销账。现不推断其它 Array 形态或根因。 |

此前本地整合 `be70d2fc` 的定向证据没有打印这两个实例的实际路由，不能回溯为 formal 已 Refine；当前结论依据 `ffd13956` 的实际观察，不是固定 `a958b736` 的主干测量，也不代表全部 V1／Project／扩展语料已盘点。

#### 合批候选 `7e8a45fa` 的后续定向实测（未合入）

该候选基于 #977 的本地修复 `a2a566d5`，另合入 factory formal-return 窄迁移 `9fa67c52` 和本 D10 账本、同源测试，共 10 个定向 selector 实测 **9/10**；尚无该候选的 workspace Check、Clippy 或完整语料／双平台证据。

| 范围 | 实际结果（仅此候选） | 销账／待办 |
|---|---|---|
| Array 工厂 element／formal 返回 | 六个 literal/factory 相关正负控通过；实际 census 的 Rooted 与 MemoryDocument 两布局、element 和 formal 均为 Refine，源实例 `koven.f.d1`（formal span 102..310）；原生 `numeric_iteration::factory_int_array_return_copies_element_or_borrow_formal` 双入口通过。 | 上述实际 formal 残余已在该本地候选窄消缺；保留相邻计算操作数拒绝进入该窄 Refine 路径的对照。待真正交付后再核主干；不外推到其他 Array 或所有旧路由。 |
| String DWARF 原源 | `llvm::debug_tests::local_variables::default_refine_dwarf_emits_string_struct_and_reassignment_stores` 通过，保留旧 String 布局、Borrow 形参、重新赋值两次 store 的 oracle。 | 窄同源现代路径有实测；旧强制路径测试暂留。 |
| dead callable 原源 | `native_skips_a_dead_callable_on_the_default_refine_route` 失败（`native_comma_when_cleanup_tests.rs:520`）；实际原生输出通过，Refine 记录仅 `[koven.main.d3]`，源码目标 `choose` 未出现在记录中。 | 当时仅知未观察到 Refine，不能据此确定具体 fallback；以下独立后继已定位并局部修复。Array/DWARF 等证据仍归属本树。 |

#### 2026-12-24 dead callable 原样有界迁移（本地，尚非 main）

- 历史 `7e8a45fa391cbc456a62e2bd2f4d99c291d61003`（tree `d9f42abbc5c806495f1ed9786333021e57edfbc5`）原始 9/10 不改记全绿；log01（`e23-d10-combined-7e8a45fa.dzn6swiz`）保留上述未进入 Refine 的实际失败。
- 后继诊断 `fac41060cc54513e516d5eeec7f01449457921d1`（tree `2001711b33476bca3b8cc94cba181afe1710613e`），log02（`e23-d10-diag-fac41060.b9r6y0ck`）：两布局实际 `koven.choose.d2`、span 93..182 为 **Compatibility**；真实型态 condition=(false,false)、then-dispatch=None、trailing-fallthrough=Some(false)、loans=2、drops=1、choose source-origin drop rows=[]。诊断通过非功能通过；此记录才确认具体旧路由。
- 修复 `55474d05032848ab92b466d4e3f427b5b8c46236`（tree `647a5d2ee3088218cfae78e07358e293ac09e089`，基线 `a958b736`）实际定向 **4/4**（`e23-d10-repair-55474d05.yovr1cia` log01–04）。私有 census 原样 Rooted / MemoryDocument 的同一 `koven.choose.d2`、span 93..182 均实际 **Refine**，上述真实型态、loan/drop 事实完全保持；原生同源默认 Refine 原样、继续条件的真实回调、原强制 Compatibility 对照均通过。仅有界修复普通非 const、直接 Boolean 调用、单个 Borrow Int 实参在真正形成前从当前 callable return Int，且已有 typed/ownership/dispatch 证明两条 if 正常边均不可能到达时的线性 trigger；普通 Checker、signature、drop 、call 与未知/继续条件门禁不变。

此原样局部迁移已在 `55474d05` 本地核销；强制旧测试仍有意保留，待 D10 真正退役再按实际消费者移除。未在该树重跑早期 Array/DWARF 项、其他旧 oracle、完整语料、双平台或全量门禁；不同树证据不累加，不将本地核销视为 main 交付或 D10 终态退役。

#### 2026-12-24 两阶段当前基线定向实测（本地，尚非 main）

共同基线 main `769de5c30673e9f06264bdff1c2cdbaffc0742be`（#979）。
阶段一 `68d6de53ce40d42dc9fbdd051a69c7ddfeb39772`（tree `ef33bee2395a1e433621e91bc8b38225624ca0ce`）
在 macOS 定向 **10/10**（每个 exact selector 1/1、EXIT 0，日志
`e23-d10-stage1-68d6.3z1ufacq/01–09.log`、`10-literal-array-control.log`）。
其中 07 是额外强制 Compatibility 对照；10 是原计划 literal Array 控制。诊断成功不等于 Refine 迁移。

| 日志 | 实际结果与仍保留的边界 |
| --- | --- |
| 01 · mixed-linear census | 原 `koven.compat_tag.d1`、span 32..66、unused Shared String literal 的两个布局当时均为 **Compatibility**。阶段二后继见下。 |
| 02 · nested output census | 原 rooted `koven.p.f.d4`、span 165..441 为 **Compatibility**，同源 `checkpoint.d1`、`hidden.d0` 为 Refine；不能从两个辅助函数推断 `f` 已迁移。 |
| 03、10 · factory Array | `factory_int_array_element_and_formal_return_routes` 对 element 与 formal 各在 Rooted / MemoryDocument 实测 `koven.f.d1`、span 102..310 为 Refine；`factory_int_array_copies_the_borrow_formal_before_closing_its_provider` 原相邻 literal/借用 provider 控制通过。 |
| 04–07 · dead callable | `original_dead_callable_returning_if_reports_actual_route_and_prefix` 两布局 `koven.choose.d2`、span 93..182 实测 Refine；默认 dead callable 原样 native、继续条件实际 dispatch、原强制 Compatibility native 控制分别通过。强制旧控制保持。 |
| 08 · DWARF | `default_refine_dwarf_emits_string_struct_and_reassignment_stores` 原结构及重赋值 store 检查通过。 |
| 09 · default loop replay census | `while(flag) {}`、`while(flag) { break }`、`while(false) {}` 各两布局共六行实际 verifier 后均 Refine，旧结构 replay 均 false；历史 forced-control 期望仅第一形状 true、其余 false。后者是旧 oracle 的期望列，不是本次新跑的强制循环见证。默认正例尚不满足旧 replay，保留原测试，继续按真实普通回边补结构证据。 |

阶段二 `49c4ed6253055529cff64663459ecd09a88c924a`（tree
`8355bc3b223da278b206a4a2e1b03dcac3840eba`）在同基线上的后继窄修实际 **4/4**（每项 exact 1/1、
EXIT 0，日志 `e23-d10-stage2-49c4.qcoglunu/01–04.log`）：

- 01：原 mixed-linear 同源 `compat_tag.d1`、span 32..66、unused Shared String 事实仍在，两布局现实际 **Refine**。
- 02：`unused_shared_non_scalar_literal_signatures_refine_without_a_broad_gate`：单个未使用 Shared String / Token 的直接 Int literal 通过原普通 Unit SSA/LLVM；复合表达式及两个 Shared String 形参的邻控仍不获新准入。
- 03：`non_scalar_signatures_project_routing_and_native_output_are_stable`：两源码普通 Unit、正反注册顺序中的 borrow_token/borrow_str/own_str 记录与 SSA/LLVM 一致，同源 native stdout 实测 `non-scalar-sig-ok\n`；非实际 CLI Project 路由普查。
- 04：`refined_linear_and_legacy_branch_helpers_coexist_in_the_native_program`：原 literal 路由与线性/main 记录为 Refine；复合控制的 compat_tag 仍不走新 Refine 路径，保留混合旧路由控制，两者 native stdout `mixed-linear-ok\n`、退出成功、stderr 空。

仅核销上述有界 Array、dead-callable、String DWARF 与未使用 Shared 形参直接 literal 迁移；
不删除仍有消费者的 Compatibility 或强制旧见证。nested-output 与 default loop 的实际结构缺口仍待独立后继；
阶段一与阶段二计数分别归属确切源码树，不互相叠加为最终整体验收。
未执行两阶段的全工作区门禁、真实 Project 路由普查、全量语料或双宿主 CI；
不将上述定向实测视为 PR/main 交付、SPEC-0341 关闭或全局退役。

#### 2026-12-24 阶段三局部退出证据与最终工作区门禁（本地，尚非 main）

继上述阶段二，以下均基于同一 main `769de5c30673e9f06264bdff1c2cdbaffc0742be`；
日志目录 `e23-d10-stage3-33bf.2q50vl5q/`。阶段一、二记录保持原确切源码身份，不回填为阶段三重测。

| 候选及日志 | 实际结果 |
| --- | --- |
| `33bfda76e9aa80bbfbbd38ef24faa3d2f6692d29`（tree `732231294071be2bc5ea88284bb7c387525bd845`），01–03.log | 定向 **1/3**：01 原样 nested 行为／Refine 断言失败，02 原样 rooted nested census 的 Refine 断言失败，均 EXIT 101；03 raw loop census EXIT 0，三形状各两布局实际六行 Refine，但旧结构 replay 六行皆 false。raw 诊断成功不是新结构 oracle 通过。 |
| `3445fab29c3a1c2da86f56e768cfab033d8eb9a2`（tree `1cb5da524e51a0537b3b51521263ba2e1b6b39a1`），3445-01.log | 两个窄子分支合流后，四处 Unit typed/owned API 包装层方法 E0599，编译停止 EXIT 101，未运行测试，不计为测试失败或通过。 |
| `862701268b6e77f2c64070f313024bec29c0d020`（tree `2dca07924079b04789589896bc21e26b89583b34`），8627-01–03.log | 按实际 Unit API 修正测试读取后，三个 exact selector 各 **1/1**、EXIT 0，详见下列证据；工作区 Check EXIT 0，strict Clippy EXIT 101（布尔表达式简化 lint），分别见 8627-workspace-check.log、8627-strict-clippy.log。 |
| `6402aca32e510fa7d53a43496ae7521eba6f597e`（tree `0781500479b464f82e1f4a88557ea95fd6e8545c`），6402-workspace-check.log、6402-strict-clippy.log | 对直接调用无 dispatch 的拒绝条件仅一个独立复核为等价的 lint hunk（+2/-2）：否定 `is_some_and` 改为 `is_none_or`，缺少 call-site 仍拒绝。该确切树实际工作区 Check 与 strict Clippy 均 EXIT 0；三个定向测试是等价祖先 `8627` 的实测，并未在 `6402` 重复运行。 |

`8627` 阶段三实测范围：

- 01 `ordinary_static_output_after_clear_does_not_restore_the_old_view`：原 static output、直接 checkpoint 和两跳 checkpoint→hidden，普通 Unit 两布局实际 SSA／LLVM 及 native 对照通过；保持 clear 后新 wrapper guard、原借用与新借用区分、真实输出与一次释放的 oracle。第三跳加深的邻控仍未获证实的新 Refine 准入；只验证该合法源码仍能生成、SSA／LLVM 验证通过且目标不在 Refine 记录内，未独立观察到确切 Compatibility 路由。
- 02 `original_nested_output_after_clear_reports_actual_route_and_effect_boundary`：原 rooted Unit 精确 emitted source callable 三项实际 Refine（`koven.p.f.d4` span 165..441、`koven.p.checkpoint.d1` 52..87、`koven.p.hidden.d0` 10..51），实际调用来源、源实例 token、DirectCall 目标和最终 PrintString 均有断言；不是以辅助函数的成功代替 f 的路由。
- 03 `ordinary_default_refine_replays_borrowed_boolean_and_distinguishes_neighbors`：原三个源码形状各 Rooted／MemoryDocument 两布局，对实际源声明、Shared Boolean 形参和源条件绑定、唯一已完成 Refine 路由与实际 SSA 函数身份断言；普通循环验证 entry→header 的 Shared loan、header 的 Read、true body 与回边携带该 loan 的各槽位/实体身份、false 正常 Return。break 邻控无反馈及循环 loan 传递；literal false 邻控实际 Constant(false)、非 Read，且相应 edge arguments 为空。由实际边、定义和来源判定，不假定 block 序号；不放松原 forced replay，原旧测试仍保留。33bf 的六行 raw 历史观察与本次严格断言分列。

仅核销阶段三上述 nested 和普通 Borrow Boolean loop 的有界现代见证。阶段二复合／混合 legacy 形态、未覆盖的 default-main 与其他实际 Compatibility、全局路由普查，以及既有强制旧测试和共享消费者仍待逐项核销。不据这三个正例删除旧路径或 oracle，也不将祖先／后继证据跨树合计为全量验收。未运行真实 Project 路由普查、完整语料、双宿主 CI；本地候选并非 main/PR 交付，SPEC-0341 尚不能关闭。

#### 2026-12-24 阶段四 · 单个未使用 Shared 形参的闭合 Int 表达式（本地）

继阶段三账本 `4ba48e6b4338fd44fcc0bb311496b72d7fc51c79`，共同基线仍为 `769de5c30673e9f06264bdff1c2cdbaffc0742be`；日志目录 `e23-d10-closed-4464.xnggusi_/`（macOS）。
- `446430f1ab8e78e814764dd00ee6413da7de1ec3`（tree `4699fd965368d3b837e89e1ddc267da8f122b8ee`）：`01.log` 错误假定 checked 分支 edge arguments 为空，实际失败 EXIT 101；`02.log` 的 `closed_scalar_unused_shared_native_return_and_checked_abort` 原生 **1/1、EXIT 0**，左结合算式返回 19、调用者 String 输出 `retained`，overflow 和 division by zero 各 SIGABRT、诊断匹配且无成功路径输出。
- `de18f76d386f2eba62a2b0fc610355c348120e50`（tree `6daddc0a908c917669304dbe1c46009cd601ddae`）：`de18f76d-structural.log` 修正实际槽位传递后，仍因旧名包含 Token 的假定失败 EXIT 101；物理类型是 `class#d0.u21`，并非用户拼写。两次失败保留。
- `bba3fcd0b3d4339cf2feafef2d9efecad3a3ac13`（tree `3b8a85620189b7983f70bbab25e58e10e1718d6c`）：`bba3fcd0-structural.log` 的 `unused_shared_non_scalar_literal_signatures_refine_without_a_broad_gate` 实际 **1/1、EXIT 0**；九正例各 Rooted / MemoryDocument 普通 Unit 实际 Refine、SSA／LLVM 通过。相邻条件、任意调用、多形参／泛型未获新增准入，field-read 正控仍实际使用 Shared loan。
  核验同源 checked 指令、Boolean failure、split/Abort、两边精确 checked-result 槽位（divide 另传 divisor），实际 BlockParameter definition、类型、后续操作、Return/Abort 绑定对应实体，不携额外 loan。Token 源声明、真实 Borrow formal / Shared loan、具体 Unit nominal 与 registry 键、未装箱 owner 空 Copyable payload 及共同来源逐项认证，不靠冻结 ID 或拼写 substring，无新 observer。
  同一确切树 `bba3-workspace-check.log` 的 `cargo check --locked --offline --workspace --all-targets` 与 `bba3-strict-clippy.log` 的 `cargo clippy --locked --offline -p lang-codegen --all-targets -- -D warnings` 均 EXIT 0（非全工作区 Clippy）。
准入仅限单个未使用 Shared String / 具体非资源 class 形参、闭合 typed Int unsuffixed literal / group / checked-arithmetic 表达式树；原来源、类型、正常表达式、无引用和额外调用／清理事实，复用真实 checked emitter 和失败边，不放宽任意 scalar/generic/多形参/调用/条件。阶段二复合控制负例保留。
4464→bba3 仅改私有结构测试、原生 oracle 不变；原生实测归属 4464，未在 bba3 重跑。阶段一至三各归原树。仍无真实 Project 路由普查、全 corpus、双宿主 CI、PR/main 交付或全局 Compatibility / SPEC-0341 退役结论，旧实现及有效测试继续保留。

Unit 直接 ABI 实际 Refine、Grouped／Map 同槽 replacement 的有界证据及未核销范围，见 [本轮逐项核销与交付边界](../../conformance/refine-extended/coverage-checklist.md#2026-12-24--本轮逐项核销与交付边界)。#988 已合入 main `bccbf1596a7032f36df519f79274ecb827d0c66a`；原 macOS Preview Independent Consumer 取消导致汇总门禁 failure，经授权仅跳过该取消项合入，不计双宿主全绿。见 [#988 已交付与后继验收更新](../../conformance/refine-extended/coverage-checklist.md#2026-12-24--988-已交付与后继验收更新)。#991 已合入 main e40f70ad1ec6599637ecd33e05cae3db30aef7ca（原 head 558f77d0 同树、macOS 取消/跳过与 Linux/F6 通过分账），不将历史测试累计为全局退役验收。

2026-12-25 对账主干 [#992](https://github.com/Halckon/Koven/pull/992) 127ac7f7：按 [SPEC-1376](../archive/specs/1376-v1-n03-nullable-when-arms.md) 将可空 when 固定形态归入普通判空视图，删除 read_then_clear/fresh_guard/work、factory_overwrite、nullable_place_argument 旧实现；当前 [static_output.rs](../../crates/lang-codegen/src/ssa/refine/nullable_when/static_output.rs) 的字面输出认证不是旧深度/DAG 证明的延续。不得复活已退役模块，应保留有效源码 oracle。
旧 e40 基线本地 1797354f 的普通 rooted Unit 共276、canonical 两图共530 次 Refine 实发射观察，均零 Compatibility/legacy/剩余未分类；仍有额外四个合法邻控实际 Compatibility。详见 [E3 当前对账](../../conformance/refine-extended/coverage-checklist.md#2026-12-25-当前对账与历史本地验收)。当前主干/候选、受影响的 return/cleanup/共享门、真实全量双入口双宿主与有效共享消费者均待复核；不能据旧树结果或局部删除宣布全局 D10/SPEC-0341 退役。本地当前合流未获新实际通过或 PR。

2026-12-26 后继本地有限普通 276、canonical 530 的实际 Refine 观察均为零遗留回退/未分类；`11f67ccd` 冻结 13 个真实 Project 同对象 **164 Refine、0 Compatibility/未分类**，`0e70416a` 独立额外合法 Project 实测 **1 Refine / 1 Compatibility**（held-in-loop），属于不同分母，不累加或推定全局。旧 `e2e2054` 随后实际定位 held-in-loop/factory 等源缺口，22:03 四个 nested 普通／forced oracle 定向 4/4 只补充有界来源与退出证据，不删除原 oracle。12-27 02:22 SGT 后继本地候选 `10a366a6`：原 held 实际额外 Project 2 Refine / 0 fallback / 0 未分类，反序打印独立合法 Project 则 1 Refine / 1 Compatibility / 0 未分类，均同一真实对象、精确原生输出；`352d04f1` imported 与 factory 三份实际 Project 共 11 Refine、无 fallback/未分类（含两个实际 generated PlannedThunk）。这些与上面的冻结13/164及有限276/530均为独立分母，旧 `0e70416a` 原 held fallback 为历史记录，不再是当前本地原顺序结果。CF/LP 公开4/4及 #994 Project graph4/4只核销各自窄交界；CB 普通生产凭据尚未发布。有真实合法反序 fallback，仍须反查生产剩余消费者和生成实例，逐项迁移后保留有效 oracle、完成必要的双入口/适用双宿主及正式交付验证；**不删除全局 Compatibility 入口或关闭 SPEC-0341**。[当前缺口与验收顺序](../../conformance/ownership-contracts/coverage-checklist.md#2026-12-26--当前剩余清单按真实缺口) 和 [冻结 Project／额外控制的分账](../../conformance/refine-extended/coverage-checklist.md#2026-12-26--冻结-13-个原样程序的真实-project-同对象路由与原生验收) 为最新证据索引。

### 尚待销账的阶段边界（按依赖分批；不是已完成的开发或新语义合同）

| 顺序 | 可退休范围与仍需的真实证据 |
|---|---|
| 1. 路由对账 | 在确定的 main／候选上记录全部 V1 已验收源、扩展语料和当前生成函数的实际归类；区分结构化拒绝、未支持、合法路径遗留 fallback 与未观察到实例。真实 Project 行为另核，缺少 Project 路由证据就记未知。 |
| 2. 消迁已证实的生产 fallback | 仅迁移真实进入 `UnitExpressionLowerer` 的源形状，先独立 scalar/text/constant，再精确分流 nullable/aggregate/call 及 Map/Range，最后 control/loop/closure 等 E2/E3 依赖组合，保留相邻错误诊断、owner/loan/drop 和退出边；先补同源普通 Unit 证据，后删实际不再被调用的方法。现阶段不做整目录删除。 |
| 3. 保留共用责任 | 对 `type_lower`、`type_plan`、`closure`、`orchestrate`、`planned_declarations`、provider/preflight 的实际 Refine 消费逐项标记。共用事实只保留一份，必要时等价迁址后按真实引用收缩，禁止将共享凭据随 fallback 删除。 |
| 4. 迁移测试 oracle | `with_per_family_lowering(` 在 #993 head `5f4181c1` 的 codegen src 有 25 个文件、43 个实际调用点，均属 test-only（不等于独立测试数）；泛型定义另位于 `refine/route.rs`，不匹配该字面检索；生产路径名的 `unit_lower/control/conditional.rs` 命中也位于 `#[cfg(test)]` 私有恢复/故障注入见证。真正普通生产 fallback 构造仍在 `unit_lower/planned_body.rs`，不能由强制测试计数推断已无实际消费者；包括 `d10_loop_replay_tests`、`native_return_control_tests`、`rc_nullable_while_*`、`lower_frontend_*_comparison_tests`。逐条确认真实旧源在普通 Unit 的行为／诊断／来源与清理身份，保留原先故障注入及有效拒绝的合同，不取消旧断言换取绿灯；仅当原旧入口的全部消费者有等价见证时才删除对应 harness。 #993 后局部普通路由补证的实测见 [D10 当前扩展验收](../../conformance/refine-extended/coverage-checklist.md#2026-12-26--d10-旧强制-oracle-的普通路由对账993-后本地候选)：snapshot、跨文件 value If、inout、nested Continue、单字段投影及空 Shared helper 已有各树真实证据，原强制 oracle 均保持，25/43 尚不表示退役完成。 |
| 5. 终态退役 | 合法 V1 范围不再路由到 Compatibility 或其他旧 body、生成函数与未分类项有相应证据，正式双入口与规定平台验收通过后，再移除 dispatcher fallback、per-family 旧实现、`migrated_family_compatibility` 和测试专用 `ForcedPerFamily`；保留真实 Unit 主流程、末端 verifier、共享设施、诊断以及未授权能力的拒绝，不将 Compatibility 直接改硬错误来替代实现收口。 |

以上当前尚无已确认的生产 delete-now 大片；不能仅因名字为 `legacy`、路径历史久远或测试运行成功就删除仍有真实消费者的实现或见证。

## 分项证据

- [D10 闭包与旧入口](unit-retirement-d10-evidence.md)：原样迁移、诊断边界、环境身份及实际清理；[当前剩余核销清单](unit-retirement-d10-checklist.md) 列当前真实消费者与退役门。
- [E2 借用交接](unit-retirement-e2-evidence.md)：Range、实参提前退出、嵌套返回和闭包逃逸。

规格与例外以 [SPEC-0341](../specs/active/0341-shared-lowering-core.md)、 [同步 Borrow 实参](synchronous-borrow-result-arguments.md) 和 [E3 当前对账](ownership-refinement-status.md)
为准。本清单不重复追踪已闭合的性能切片、纯命名清理或已明确不属于当前 Phase 的能力。

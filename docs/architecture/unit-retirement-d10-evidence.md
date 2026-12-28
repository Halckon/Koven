# Unit 退役账本：闭包与旧入口证据

> **性质**：本地测试证据，非规范 · **状态**：current · **读取时机**：复核 D10 闭包、循环环境、旧入口和退役的原用例时 · **唯一真源**：原源码、定向测试与逐条注明的 Git 快照

对应的未关闭边界与统计口径见 [Unit 管线退役阻塞账本](unit-retirement-blockers.md)。以下保留已验证的窄形态和历史对照，不作为合并树的 CI 声明。

D10-01 的 `sibling_source_loans` 两个非法跨出用例已退役（`3d6aad67` / `3f520e57`）。严格 MemoryDocument 与 Rooted 都在两处
捕获 `xs` 上报 L0135，并共同标注循环体内原声明。合法同轮闭包验证两个实际环境各自结束借用，
两个调用顺序均只有第二次调用完成后唯一释放共同来源。
第三个原样（292 B）也已退役：双布局在两处真实逃逸引用报 L0135，均标注同一个循环局部声明，无可用产物。[同轮合法包装](../../crates/lang-codegen/src/ssa/guarded_capture_unit_retirement_tests/same_round_sibling.rs) 验证两个真实共享 loan 各随不同子环境移入包装槽，指向同一个实际 xs；调用并销毁包装后才唯一释放 xs。旧回放中跨出 break 后的条件析构候选不代表合法路径，不延长词法作用域。

D10-01 可空闭包跨轮旧例已退役。原样 584 B 保存在[普通 Unit 回归](../../crates/lang-codegen/src/ssa/unit_lower/orchestrate/local_nullable_intake.rs)，两布局在 `chosen` 处拒绝 L0138（只读父环境的嵌套 move），不发布可执行产物。合法对照由普通 Unit 入口验证真实 SSA 和 LLVM；同一闭包形成点在两轮产生两个实例，旧环境由可空循环头列取出、实际调用后仅释放一次，更新的实例在耗尽后释放。Mac 原生零轮与两轮证明旧、新两个 List 背衬的实际指针身份与各自释放次序，保留 caller 的 flags 所有权。限于已证明的直接携带形式，不包括 callable Value 形参或一般可空 callable ABI；未跑 Linux 原生或全量 CI。

D10-03 更正：`118f74ba` 已把 `error_nodes_do_not_create_ownership_cascades` 迁到
`analyze_unit_recovery`，MemoryDocument 与 Rooted 都复验通过。普通严格入口仍拒绝 malformed
输入，恢复入口单独保留原「无额外所有权级联」断言。Map 六种替换／退出组合仍各跑两种
Unit 布局；原旧实例地址／槽位 oracle 移到既有 core 单测流程，保留同一组原源码与断言。

D10-03 的直线 opaque owning callable 已迁移到[原样普通 Unit 回归](../../crates/lang-codegen/src/ssa/guarded_capture_unit_retirement_tests/callable_slots.rs)：
严格 Unit 无延期，`cb()` 的来源是原具名参数而非猜测的 lambda；同一参数在对应 `CallReturn` 唯一清理并保留名称标记。
两个实际具体布局经内部同步直边进入同一 SSA worker，普通 LLVM/native 路径验证实际调用与释放。
直接将 `run` 选作 host entry 仍拒绝；Borrow callable view 是独立的非拥有对照。
原样 `loop_phi_layout_keeps_uncaptured_owned_parameter_in_header` 已由[普通 Unit 回归](../../crates/lang-codegen/src/ssa/guarded_capture_unit_retirement_tests/invariant_action.rs)取代：原 `action` 从入口进入实际循环头，在回边和耗尽边沿同一拥有值传递，不使用猜测的 lambda；原 `flags` 保持共享借用，耗尽先结束 provider 借用，再调用 `action()` 并唯一析构该 owner。普通 SSA/LLVM 与 macOS 原生验证空列表和多元素列表，不扩大到 owner 交换、一般循环或可恢复展开。
原样 `loop_phi_layout_keeps_opaque_owned_parameters_and_bindings` 已由[普通 Unit 回归](../../crates/lang-codegen/src/ssa/guarded_capture_unit_retirement_tests/opaque_swap.rs)取代。两个实际 owner 按原参数顺序进入循环，真实回边交换两列，耗尽先结束传到出口的 provider 借用，再按 `f()`、`g()` 的顺序分别调用和析构。只复制一个回边 owner 的同类型反例在结构和支配检查后仍被 scoped verifier 拒绝。Mac 原生零／一／两轮验证调用顺序和 11 个分配的逐一释放。
原样 `snapshot_binds_the_full_rhs_even_when_its_capture_origin_is_opaque` 已由[普通 Unit 回归](../../crates/lang-codegen/src/ssa/guarded_capture_unit_retirement_tests/opaque_rhs_acceptance.rs)取代。真臂把同一个原 List 移入局部闭包并释放未选的传入闭包；假臂转移原闭包并释放未选 List。两臂把实际完整值传给同一个 `f()`，随后唯一析构。LLVM 中 worker 和 caller 的存储各自按原地址结束，不借用合流指针结束寿命。Mac 原生执行两臂并校验四个分配逐一释放。

旧 pending-callee 的两个原样 `f(consume(f))` 和条件臂 `consume(f)` 已退役
（修复 `b5e7633f`，退役 `fae25771`）：具名的实际 MoveOnly 闭包在实参求值期间
持有共享借用，两布局均在试图转移的 `f` 上报 L0135，不发布可执行交付。正常 Borrow、
调用后 Move 与实参提前返回均有近邻对照。opaque own 参数身份由上面的普通 Unit 回归保留。
旧 `pending_owned_closure_drops_slots_only_before_value_delivery` 已由[原样普通 Unit 验收](../../crates/lang-codegen/src/ssa/unit_lower/orchestrate/pending_owned_intake.rs)替代。
两种布局都对原样 269 B 验证实际分支、临时拥有者和不同的具体 callee：第二实参提前返回只清理已选环境，不发起调用；
正常 dispatch 移交同一环境且调用方不再析构，被调方调用后唯一清理。Mac 原生四种组合证明未选 List 先释放；
正常调用读取的正是仍存活的选中 List，提前返回不调用，两种路径各只释放所选 List 一次。环境为内联值，无独立堆分配。
范围限于精确的内部具体布局实参与后续裸 return，不等价于普遍 opaque 拥有形参或跨布局合流；
无 Linux 原生或全量 CI 声明。标量 Borrow 的原 SSA 正例与 Unit 型参数的不支持边界照常覆盖。

**D10：`ownership_iteration` 中旧 Single 入口见证已清零。**

最后一条 `nested_known_and_opaque_capture_defers_until_full_origin_is_saved` 由[原样普通 Unit 验收](../../crates/lang-codegen/src/ssa/guarded_capture_unit_retirement_tests/nested_opaque_adapter.rs)替代。零轮保留原薄闭包；首轮真实 Break 时，真臂移交本轮 List 闭包，假臂移交原参数闭包。外层只拥有实际选中的内层描述符，沿真实边抵达 `f()`，再唯一析构。独立 verifier 拒绝类型与支配仍合法的真实条件边互换；Mac 原生核对三路输出及七个分配身份各唯一释放。没有把旧延期或普通 lowering 拒绝当作替代。

生产公开的 Single 类型与所有权入口 `check_types`、`check_ownership` 不再导出。其历史内部断言留在测试构建；普通 Unit 名称解析还共用逐文件解析实现，Unit 最终类型检查也保留共享内部逻辑。不扩大为任意 owning callable、任意嵌套字段或公开 ABI。

这里的参数来源不等于 owner 身份：[现有 Unit owner 观察器](../../crates/lang-frontend/src/ownership_checking/compilation_unit/dataflow/drop_planner/owner_transport.rs)的 `parameter_owner` 只为内建 `String` 建立身份，其他类型会拒绝该观察路径。不能用闭包来源和 Drop 事实拼出 opaque owner，也不能靠放宽观察器完成迁移。

已迁移的直线、不变单 owner 循环、双 owner 交换及封闭两臂 RHS 安装仅覆盖 [ADR-0034 §4.1](../adr/accepted/0034-refine-closures-and-callable-views.md#41-内部同步直调用的封闭-owning-例外) 与
[ADR-0009](../adr/accepted/0009-concrete-closure-internal-abi.md) 限定的内部同步直边。最后一条仍需要嵌套捕获和实际提前退出的证据。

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
| [原样普通 Unit 验收](../../crates/lang-codegen/src/ssa/guarded_capture_unit_retirement_tests/nested_opaque_adapter.rs) | 具体 lambda 与 opaque 参数混用 | 最后一个旧 Single 见证已迁移；仅封闭的零轮／真实首轮 Break，输入参数与两处 worker 私有背靠的寿命独立 |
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

## 2026-12-28：普通 Direct Unit 条件邻控的定向迁移

固定本地 `c9dc91f2c5f07c9002e32e82183b068612352bb2` tree `9bfdbbaa7b22db2014eb15c7251bad0ca37f3d53`（main5fb）；原 [direct_unit_abi](../../crates/lang-codegen/src/ssa/unit_lower/compatibility_census/direct_unit_abi.rs) 严格 selector 1/1 PASS。rooted/memory 每个实际条件均正常 lower、SSA verifier 和 LLVM；未重跑 native 或全局普查。
- SourceId0 computed `1 == 1` / `1 == 2` 各 13..62，effectful `choose()` true/false 分别 70..121 / 71..122，各两布局均真实 Refine（8）；保持实际两个 Int literal 比较、谓词真假分支结果、单次真实直接调用与静态输出、untouched incoming Shared Unit，无合成读取/结束/drop。
- 更宽 `1 + 0 == 1`（13..66）和 `choose` 多一次输出（88..139）两布局实际 Compatibility（4），是有意保留的合法阻塞对照，不算迁移失败，也不能据此关闭 R10/R14 或 SPEC-0341。旧 entry/produce/ignore 实际8 Refine，旧 literal If/算术控制及强制路径保持。独立 R01/R05 等固定树原样结果不累加为同树全集。

`cache/evidence/d10-c9dc91f2c5f0-actual-20261228-140930/`：逐项复核6个日志哈希及实际 test binary。

| 项目 | 状态 | stdout SHA-256 | stderr SHA-256 |
|---|---|---|---|
| `01-cg-compile` | PASS | `4381fd46bf78b5c2b9b0ef3314ec96a4f31b232a16a32c1be981aa5755fba58f` | `0aad56b83d4e7ad041ecf6881f0db47b0f1bb54aa43ef3c89d5ae2f802049c42` |
| `list-codegen` | PASS | `d8dbf7a197209fa0e2475556e78da716be778f7cba6eba8b755cc491ba72ca85` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `original_direct_unit_abi_reports_actual_route_and_argument_identity` | PASS | `783d77bdea16c7315320a68c52c917d3ef050c5871e9521254ad11a09d44c1bf` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |

lang_codegen test binary SHA-256 `503c5ce7c323c19ffd45854ab4408c31bb428550f03d34670f335eff19f0bbde`。

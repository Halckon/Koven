# 所有权内核影子对照

> **性质**：当前实现事实 · **状态**：current · **读取时机**：修改所有权内核投影、影子对照或其 CLI 开关时 · **唯一真源**：`lang-frontend` 的 `ownership_checking::kernel_projection`、`lang-cli` 的 `ownership_shadow` 及直接测试

[ADR-0048](../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md)：`ownership_checking::kernel_projection` 把已通过名称与类型检查的顶层函数投影为 `lang-frontend-kernel` 的输入，无法证明的形态返回范围外原因；`kernel_projection::shadow` 在前端所有权检查取走 typed 产物之前算出内核结果，再与前端已产出的诊断按函数对照（一致、静默丢失、内核更严、区间不同、诊断码不同、冲突来源不同、内核失败、范围外、前端不支持）。前端仍是唯一判定者：对照结果不产生诊断。CLI 仅在 `KOVEN_OWNERSHIP_SHADOW=1` 时运行对照，在 stderr 输出文本报告（`--message-format=json` 下同样是文本行，不是 JSON 记录）；标准源码按逻辑路径与内嵌文本识别并排除。常量单元、未走到普通所有权检查的单元报告为未对照；词法、语法或装配阶段即失败的输入不输出报告。报告基于名称 snapshot 上最后一次普通所有权检查；`build`/`run` 选中入口后的 process display 补全重检不参与对照；`kovenc test` 在发现阶段和为每个测试生成目标时各做一次前端检查，开关开启时每次都输出一份报告（N 个测试共 N+1 份，内容相同）；前端仅报告自身能力不支持时不作语义判定。其余投影成功而内核判为不支持或无效即“内核失败”（`kernel-failed`），计为分歧。离线语料对照 `scripts/loan_kernel/phase2_replay` 复用同一投影。

## 对照范围与证据

- 内核首个拒绝须与前端同源、同一顶层函数内的一条语义诊断匹配，核对完整主区间和拒绝码。内核给出冲突或声明来源时，还要在该条诊断的同源标签中找到相同区间。未映射码、不同区间或缺失来源分别暴露差异。该检查不覆盖所有诊断的数量、次序、标签角色或文案。
- L0164、L0167、L0170 单独出现时归为前端不支持。混有语义诊断时仅在语义诊断中匹配。零跟踪槽的函数没有内核判定，仍对照前端有无拒绝。[离线测量](../../scripts/loan_kernel/phase2_replay/README.md)单列零槽、范围外与多图。
- 借用返回比较同一函数内声明的来源形参与实际根。移动专属普通局部可由同类型构造、无插值字符串或同轮已选中且无接收者的自有结果直调证明独立持有。后两类还须排除实参转换、未证明的临时借用和无法定位到名称的分组读取。核对范围限于直线与简单名称条件的 `if`，借用别名、未跟踪根与复杂控制流保留范围外结果。详见[返回来源回归](../../crates/lang-frontend/tests/ownership_borrow_origins.rs)。
- 显式返回的直接调用可在局部来源旁共享读取 List、MutableList 或 Array 的元素。[借用返回投影](../../crates/lang-frontend/src/ownership_checking/kernel_projection/borrow_return.rs)用同轮实参绑定区分来源形参与辅助读取，后者限于名称根、整数常量或名称下标和无需转换的元素。证明还要求能精确定位先前的读取。元素本身不作返回来源。[局部初值的直接调用](../../crates/lang-frontend/tests/ownership_borrow_origins/indexed_fields.rs)可同时借用和尝试移出移动专属一级字段。实参按源码顺序交给已有权限检查，不能由稍后的返回来源错误覆盖初始化期间的冲突。
- 来源错误保留完整返回表达式与声明名区间。已移动值的读取错误优先，指向名称或末级字段。预留借用仍保留整个实参作为冲突来源。不可达出口不产生来源拒绝，循环体内可达的来源错误会阻止所在循环的回边诊断。
- [控制流投影](../../crates/lang-frontend/src/ownership_checking/kernel_projection/control.rs)使用同轮的普通布尔结果和有限域穷尽前缀。有 subject 的 `when` 依次比较选择器，前一项命中就能进入臂体。常量单元保留独立的短路计划。闭包最后使用跳过不可达臂和选择器。若普通控制流仍有通往已结束持有的边，该函数退出影子比较。
- 共享捕获保留外层权限，区分本来就不可写的 L0134 与仅因捕获受限的 L0135。非拥有根的 move 捕获报 L0138，形成失败时不采用该闭包体的语义拒绝。字段名、共享实参、显式独占标记、下标根与整个下标表达式分别保留其诊断位置。
- [顺序容器元素](../../crates/lang-frontend/src/ownership_checking/kernel_projection/element.rs)按同轮元素描述符核对根、下标和容器能力，复用正式检查的整数折叠。同一调用内，只有同根的两个已知且不同的逻辑下标可以分离。元素借用和写入不改变根可变性。`Op::Write` 在根名核对可用性，再考虑同块右值错误、权限与持有冲突。跨层调用的隐藏保留仍按整根处理，可能分离而缺少证据时退出对照。
- [调用判定](../../crates/lang-frontend-kernel/src/ownership/loan.rs)按源码顺序逐项核对跨语句持有与同调用冲突。普通共享或独占借用下，借用根不能按值交付。预留接收者和迭代来源会使冲突优先，标签仍取最早的重叠持有。直接遍历 List 或 View 的借用别名只使用父借用。Map 迭代和 `take`、`drop` 的迭代借用保留原根与字段范围，退出循环时独立关闭。
- [字段实参投影](../../crates/lang-frontend/src/ownership_checking/kernel_projection/field_arg.rs)区分共享字段本身和借用临时可空包装。若后续实参再次使用同一根，先执行已确认的按值复制。把可复制字段转为对应的可空形参时，读取原字段后借用包装。前序的整根移出和重叠独占仍须按实参次序检查。迭代来源保留完整的括号区间，不能用末级字段的读取位置替代。
- [持有借用和分量移出](../../crates/lang-frontend-kernel/src/ownership/borrows.rs)在一级字段之后保留可解析的声明路径。相同根上的两条路径逐级比对，前缀相同且一条已结束时仍重叠。结构校验逐级核对所属类型。借用根移出字段通常先报 L0133，迭代来源和两阶段预留仍优先检查重叠。缺少路径证据时不能据此分离兄弟字段。
- [整根替换](../../crates/lang-frontend/src/ownership_checking/kernel_projection/write.rs)按求值次序检查右值和目标。借用仍存续时，投影分别提供目标名和右值区间。右值已被拒绝时，[组合判定](../../crates/lang-frontend/src/ownership_checking/kernel_projection/verdict.rs)保留该次拒绝，右值成功才采用目标处的冲突。联合路径恢复区分无需回边即可到达的首轮和后续各轮，沿用同一份状态预算。未标记的中立输入维持原判序。
- [选择闭包](../../crates/lang-frontend/src/ownership_checking/kernel_projection/selection.rs)只展开两个具名环境的直接二选一。每个环境可直接共享捕获多个可跟踪根，逐一校对声明、初始化表达式、捕获符号、根槽和作用域。签名与名称必须来自同一轮解析。选择入口除图上可达，还要求同轮类型事实证明前序语句能够正常继续，防止无后继的条件保留虚假的捕获冲突。分支入口逆序关闭未选环境的捕获，回调每次都使用所选环境的全部根。同步消费结束后先归还实参，再逆序结束该环境的捕获。按函数值形参和静态调用点核对直接调用或以同一整数参数、递增阈值保护的调用。原样返回选中闭包时核对 L0137 及形成位置。所选环境结束只在影子图中推导，正式动作表没有新增动态来源。
- [合流后的捕获冲突](../../crates/lang-frontend/src/ownership_checking/kernel_projection/selection/origin.rs)需要改变来源顺序时，两个选臂都须在同一直接操作上产生完整的首错。逐臂核对根、来源区间和有效持有次序，保留合流前已存在的普通借用。闭包体中的借用局部按同轮初始化表达式核验，其他借用结果调用不能共用这份证明。常规次序下也会排除实际引用未证环境的拒绝，避免用 L0164 回滚的捕获解释后续 L0135 的冲突或 L0137 的形成位置。
- 同根的前序实参已进入调用时，[可确定身份的一级字段](../../scripts/loan_kernel/phase2_replay/tests/general_field_arguments.rs)与移动专属元素的移出尝试随 `CallUnit` 按实参顺序检查。字段区分兄弟与重叠，借用根受原移出限制。自有根上的重叠冲突优先于禁止移出。失败的字段移出不保留整根，不能遮盖前面仍存续的借用。嵌套调用只继承求值期间仍活跃的持有。根名或字段名用于定位不可用，完整实参用于定位重叠借用的来源。已知为临时值的直接容器 `size` 在此前只有共享访问时即时读取。整根资源清理、独立移动来源查询和离线整根实参核对均不接收字段或元素移出。
- [嵌套实参](../../scripts/loan_kernel/phase2_replay/tests/general_field_arguments/nested.rs)仅在同根整值交付或字段独占之后存在必败的字段移出、每个前序操作数都可核对时，把末项一元直调中的访问留在原权限序列。末项须产生自有的 Copyable 结果，且无转换、隐式接收者或其他控制流。该序列只用于核对首错和来源，不能充当内外两次调用的声明、借用结束或清理证据。
- 全仓门禁核对最低一致函数数、已知范围外的路径、函数、原因和次数，以及整文件退化为无报告、未对照或空报告的情况。已登记的早期失败夹具和常量单元单列。已产出对照报告但 `check` 退出 2 的文件单列为 `exit_2_with_report`，仍参与影子计数。门禁无法单独检测文件删除或文件内少数函数遗漏后被其他新增函数抵消。
- 循环次序检查只借用外层和每个 lambda 的输入图。各次查询独立计算静音循环头、首轮拒绝和回边位置。开销见[单图测量](../../scripts/loan_kernel/phase2_replay/README.md)。
- [直线调用离线重放](../../scripts/loan_kernel/phase2_replay/tests/call_diagnostics.rs)先核验同一轮调用图，再按顺序对照单文件样例的全部错误、主区间、冲突或移出来源和选中形参。该实验限于直接调用和整根移动，线上影子仍只匹配首个拒绝。
- [条件交付重放](../../scripts/loan_kernel/phase2_replay/tests/resource_trace.rs)按实际目标声明、调用位置和入口构造点区分两臂的资源实例。条件清理延后时，E2 可能仍发布部分动作。[双根样例](../../crates/lang-codegen/tests/fixtures/prepared-partial-resource/two-roots.ko)在公共返回点只发布无条件根的普通清理。[准入核对](../../scripts/loan_kernel/phase2_replay/tests/call_cleanup/prepared.rs)和[实际 SSA 核对](../../crates/lang-codegen/src/ssa/lower_frontend_resource_deinit_tests_prepared_partial_resource.rs)分别消费同一源码。它们只在测试中运行。
- [单层循环资源交付](../../scripts/loan_kernel/phase2_replay/tests/resource_trace/iteration.rs)从两项布尔参数和更新次序独立求出零、一、两轮的可达返回。每次初始化按构造位置和执行轮次区分实例，交给直接函数的实例退出调用方清理。核对轮末和函数出口的逆序析构，并用[路径解释器](../../scripts/loan_kernel/rust/tests/support/flow_paths.rs)反查静态清理和标志写入。此证明要求界内路径能覆盖每一个静态清理点和占用状态。正式动作只按静态位置对照。
- [循环中的条件交付与共享回调](../../scripts/loan_kernel/phase2_replay/tests/loop_callback.rs)在同轮名称和类型上核对两个入口调用、计数器、资源构造与实际绑定，按实例核销回调归还、交付和清理。单层循环至多四轮，普通回边与 continue 分别核对。正式延后位置和静态捕获另作对照，动态析构归属仅有离线证据。
- [布尔短路交付](../../scripts/loan_kernel/phase2_replay/tests/call_cleanup/short_circuit.rs)接受独立短路表达式或不可变、非空布尔局部的直接初始化，右侧调用按值接收一个具名资源。初始化结果不占用资源槽。离线重放先核对实际返回类型为 Boolean，再用 `CallUnit` 记录调用方的权限和交付。求值路径交付一次，跳过路径保留两个实例并逆序释放。两条路径都不能据此获得正式 Refine 准入。
- [短路结果控制 if](../../scripts/loan_kernel/phase2_replay/tests/resource_trace/guard.rs)时，可直接读取表达式或读取紧邻条件的不可变布尔局部。保存结果时按同轮符号、类型和使用位置绑定读取，延后仍落在初始化表达式和外层 if。按同轮已选声明的布尔字面量和入口形参两值确定真臂是否执行。B05 按布尔值求路径，B06 按右侧交付是否发生筛选路径。两者须在两条可达路径上逐项一致，完整的四条结构路径另用于检查清理计划。按已验证求值点核对静态交付，不依赖基本块编号。即使真臂不可达，正式表中仍有两处静态交付，两个条件分别延后，普通析构表为空。

## 跨线程闭包实参

[直接交付的 move 闭包](../archive/specs/1067-v1-thread-capture-shadow.md)按调用绑定区分线程边界。
投影先对实际捕获生成读取或移动，再把捕获来源的 Transferable 能力及整个实参区间交给
`Op::ThreadCapture`。未跟踪的只读 Copyable 捕获用代理槽传递能力。内核只检查可达交付，
保留形成错误，不重新读取已移出的槽。
`Projection::check` 按闭包嵌套层级合并判定。捕获形成失败时不选该闭包体内的拒绝，
闭包体失败时优先于交付错误。交付拒绝保留实参区间和透明分组。

## 接管前的离线验证

- [K02](../../scripts/loan_kernel/phase2_replay/tests/k02_eligibility.rs) 固定三份输入中七条必测记录，
  另列字段、借用、分支、循环和闭包五条范围反例。同名函数按单元区分。
  `AgreeAcceptedWithoutUnitDrops` 只确认接受结论，不能计作已核验清理。
  内核给出历史移动点时，在标签排序去重前核对首个标签的角色、唯一性和同源位置。
  角色由当前诊断文案识别，值和接收者分别匹配。形参位置不能代替历史移动点。
  对单块无接收者直接调用的名称实参，L0131 还按 Phase 2 的实参映射逐条核对
  [已选形参](../../crates/lang-frontend/src/ownership_checking/kernel_projection/shadow/k02/declarations.rs)。
  按值、共享及独占传参均要求标签位于历史移动点之后，声明文件与区间一致。
  已投影的按值和共享实参若仅给名称加括号，L0131 的形参映射使用内层名称位置。
  [独立等价验证](../../scripts/loan_kernel/phase2_replay/tests/k02_cases/equivalence.rs)从同轮声明、类型、
  已选调用和求值顺序建立预期，分别与内核和正式前端核对。每次初始化单独追踪交付、覆盖和析构。
  [离线诊断候选](../../scripts/loan_kernel/phase2_replay/tests/k02_cases/candidate.rs)以完整内核拒绝序列和同轮定型结果
  构造直线整根消费调用的 L0131，按函数及单元核对正式诊断对象。一次调用可报告多条错误，
  按源码中实参次序排列，具名参数按当前映射取回跨文件形参。整根赋值或局部绑定读取失败时，
  候选另核对转移两端，保留原移出位置，不附加形参。CLI 和 LSP 仅共享测试源码。
  [单块多诊断](../../crates/lang-frontend-kernel/src/ownership/linear.rs)另有新局部绑定恢复入口。
  在本投影中，`Transfer` 仅由局部声明生成。移动失败仍报告来源错误，后续读取新名字时按已绑定继续检查。
  该恢复仅用于影子多诊断和离线候选。原通用空槽规则、`ReplaceFrom`、首错与清理保持不变。
  含闭包或返回来源错误的复合投影和多块仍走原路径。
  投影直接读取当前源码快照，保留声明的 `SourceId` 与区间，回放时再核对完整源码长度和基本块区间。
  拒绝侧按原序核对主区间、形参标签和首次移出位置。四条接受和两条拒绝可对照正式产物。
  对 `rejected.ko` 的 `take`，[历史单文件前端测试](../../crates/lang-frontend/src/ownership_checking/checker/k02_rejected.rs)
  保留完整文件的三条 L0131，另行只读运行历史规划器。它与内核回放按[原文指纹和区间](../../scripts/loan_kernel/phase2_replay/tests/k02_cases/rejected_witness.rs)
  核对同一形参在函数体出口的一次无条件析构。隔离源码不能替代原文件。
  正式 Unit 仍拒绝验证，交付与清理表为空。补充证据只证明离线清理义务，清单仍不满足生产接管条件。
  [整单元核验](../../scripts/loan_kernel/phase2_replay/tests/k02_cases/unit_review.rs)逐行绑定同轮分析。
  [清单凭据](../../scripts/loan_kernel/phase2_replay/tests/k02_cases/admission.rs)取自实际声明，
  同单元的行必须出自同轮完整比对，词法析构和立即释放分开计数。
  [联合预检](../../scripts/v2_m1_k01_audit.py)的 `--k02-preflight` 结合历史工时与当前检出版本的清单回放，
  将清理缺口和成本缺口分别报告。离线单测通过只说明预期结果得到验证。
  拒绝、范围混合、证据不完整或失败时保留完整旧产物。它仅验证固定离线输入。
  [只读入口](../../crates/lang-frontend/src/ownership_checking/kernel_projection/shadow/k02.rs)在对照前
  复用分析产物的身份校验。类型与名称、所有权与类型必须来自同一次对应分析。
  请求源缺失、重复或解析文件来源不匹配时，在索引的声明名位置报告内部失败，不拼接不同轮次的证据。
  请求文件的顺序决定报告顺序，同一文件内按声明位置排序。
  单块清理先核对自有槽的符号映射。槽位越界、重复绑定、缺少自有槽映射或清理动作找不到符号时报告内部故障。
  非自有代理槽无需符号，不能承担自有值的释放。
  [声明索引](../../crates/lang-frontend/src/ownership_checking/kernel_projection/shadow/k02/declarations.rs)
  按本轮文件建立。单块中的形参与局部初始化定位声明，整根转移定位初始化右值。
  同一条解构语句按 Phase 2 的构造器字段顺序核对槽位，消费式拆分只给移动专属分量建槽。
  单块投影对纯移动值按符号逐次核对释放。覆盖同一个槽三次不再折成一个符号。
  前端可以在最后使用后提前释放，不比较纯移动值的具体释放时刻。多块和闭包仍仅对照集合。
  当语句级 `Nothing` 调用不返回，[对照层](../../crates/lang-frontend/src/ownership_checking/kernel_projection/shadow/k02/divergence.rs)
  区分图闭合时补入的离域和先前已发生的覆盖或真实离域。发散调用与外层部分调用仍借用的纯内存根
  不记为提前释放。分支内只按符号核对更早的释放证据，不给内核图或正式检查器增加清理动作。
  [三步矩阵](../../scripts/loan_kernel/phase2_replay/tests/k02_cases/sequence.rs)为两个同型根分别提供
  移出和新值赋值，生成 64 个函数体。离线按单元检查，原生合并可运行函数并观察构造实例的析构顺序。
  [随机差分](../../scripts/ownership_k02_shadow_fuzz.py)按种子检查目标函数是否完成对照。
  四个辅助函数的结果不能抵消漏检，只有空 main 可以排除。按生成时记录的根移出和重建顺序，
  独立核对每条正式错误的完整位置、历史来源及适用的形参标签。局部转移不附形参标签。
  同一脚本的 `--transfers` 复用进程检查和诊断定位，按两类资源、作用域、来源及目标状态和是否追读
  生成 48 个程序。新名字按绑定恢复，已有目标仅在成功接收新值后重置移出历史。
  [交错调用](../../scripts/loan_kernel/phase2_replay/tests/k02_cases/call_targets.rs)按原文位置、声明和实参根
  核对相同签名的两处声明。拒绝时仍核对同轮调用和实参合同。
  [整根转移](../../scripts/loan_kernel/phase2_replay/tests/k02_cases/matrix.rs)分别追踪实例构造点、当前绑定和原槽移出位置。
  新绑定、覆盖及自赋值共用七组原生预期。失败赋值同时核对投影两端与后续诊断。
  [多文件回放](../../scripts/loan_kernel/phase2_replay/tests/k02_cases/multifile.rs)将同名、同字节区间的
  两处调用按来源、选定声明和分析轮次分别核对。任一文件拒绝时，整个单元都不获得执行能力。
  [双入口核验](../../scripts/check_ownership_k02_entries.py)复用集成流程的两个工具，
  核对 CLI 开关前后与 LSP 对照组的主次位置和顺序。跨文件命名实参即使同码、同主位置，也须逐条核对形参标签。
  声明单独移动时核对未改调用方的两条标签，关闭编辑覆盖后从初始化时的 source-set 恢复。
  验证时磁盘上的两份文件均与初始源码不同。
  [K02 专用报告](../../crates/lang-cli/src/ownership_shadow.rs)的 `agree_cleanup` 只统计已核对清理的函数，
  包括核对后确无清理义务的情况。整单元有诊断或延后时，未核对完整清理的接受函数单列为 `without_unit_drops`。
  [扫描器](../../scripts/check_ownership_k02_shadow.py)拒绝未区分两者的旧汇总。拒绝和延后不补发清理。
  固定语料扫描对每个文件只启动一次 check，同时采集常规和 K02 报告，核对比较状态、顶层函数数和前端不支持数。
  缺报、未比较和零函数三类按[共用规则](../../scripts/check_ownership_shadow.py)核对路径与退出码。
  [重新装配](../../crates/lang-cli/tests/ownership_k02_shadow_cli/assembly.rs)使用原始样本的逻辑路径或补齐同包提供方，
  另验单文件无法进入普通检查的两份输入。不会把项目中的核对结果补入单文件统计。
  同一组进程测试用缺失入口区分所有权失败与后续入口选择。任一文件拒绝或延后，其他文件也不计清理一致。
  [离线评审](../../scripts/loan_kernel/phase2_replay/tests/k02_cases/unit_review.rs)区分原拒绝单元中诊断已对齐但缺清理表、
  对照行缺失和错误轮次。三者均保留整份前端结果。
- [K03](../../scripts/loan_kernel/phase2_replay/tests/k03_consecutive_inout_contract.rs) 按调用及实参
  核对独占开始和共享归还。显式 `inout` 的结束由参考轨迹核对，公开表仍缺两处结束。
  [原生对照](../../crates/lang-cli/tests/ownership_shadow_cli/k03.rs)与离线轨迹使用相同的更新和消费操作，区分同根与交换根。
  第二次调用也覆盖倒序具名实参，共享实参先求值，独占实参后求值，分别绑定第二和第一形参。
  第二次调用若共享与独占指向同一根，核对本次冲突的主位置、较早实参和所选形参，保留前端拒绝。
  在单块、无接收者的直接调用中，[只读影子](../../crates/lang-frontend/src/ownership_checking/kernel_projection/shadow/k02/declarations.rs)
  也核对同一调用中整根实参的 L0135 冲突起点和已选形参。共享实参保留透明括号，
  独占冲突使用 `&` 的位置。外部持有的借用和多块路径仍沿用原有区间核对。
- [K04](../../scripts/loan_kernel/phase2_replay/tests/k04_branch_reinit_cleanup.rs) 核对双臂 `if` 中
  旧值覆盖、交付再赋值、汇合与提前返回。前端只核对静态动作。
  [原生对照](../../crates/lang-cli/tests/ownership_shadow_cli/k04.rs)核对四组八条路径的输出和实例析构顺序。
  [when 静态核对](../../scripts/loan_kernel/phase2_replay/tests/k04_cases/static_drops.rs)按同轮声明与语法树
  逐行检查具名根和临时量的清理点与来源。合流位置记录可达的最早来源，路径回放另核对实际选中的实例。
  [when 回放](../../scripts/loan_kernel/phase2_replay/tests/k04_cases/when.rs)直接读取通用投影，
  用赋值与调用位置绑定分支方向，在相同的四组变体上核对八条路径及原生析构。
  一臂移出后未重建的条件清理保留延后状态。

## 实现与测试位置

| 位置 | 内容 |
|---|---|
| `crates/lang-frontend-kernel` | 零依赖所有权判定内核；投影用 `ownership::check_flow_in_loop_order`：判定同 `check_flow`，循环中的拒绝按前端的报告次序取位置（SPEC-0978），循环之后的代码见一轮循环体中的移出（SPEC-1004），回边状态经投影登记的整个循环条件送往出口（SPEC-1006）；外层改用 `check_flow_in_loop_order_with_round`，另得所选拒绝是否来自首轮（SPEC-1012）；`quiet` 循环头不报回边（SPEC-0996）；带 `&` 的实参根不确定可用时先在名称处报不可用（SPEC-0976、SPEC-1003） |
| `crates/lang-frontend/src/ownership_checking/kernel_projection/` | 投影（`project_function`）与 `shadow` 对照；`shadow/tests.rs` 判定表与 compare 过滤；`Projection::check`（`verdict.rs`）合并外层与各 lambda 体的判定，捕获不可用或与持有中的借用冲突的 lambda 忽略其体的拒绝（SPEC-0990、SPEC-1017）；体被拒绝的 lambda 把其词法外层循环头交给外层，这些循环不报回边（SPEC-0996）；同一调用中经成员折算为整根共享保留的根，后续操作数只作共享使用时照常投影，其余使用为范围外（SPEC-1005）；移动专属一级字段的写入先移入右值再投影为 `Op::Write`（SPEC-1007）；多级字段链的赋值在链的有效可写规则与一级字段相同、且同一根上没有来源更深的持有中借用时，按一级字段投影为 `Op::Write`（SPEC-1015）；以移动专属元素下标为初值的 `borrow val` 按普通 `val` 的元素移出投影（SPEC-1008；R-loop 后循环体内亦同，SPEC-1036）；移动专属借用局部的消费与借用局部/`for` 元素的显式 `&` 独占借用经不可变 `Root::Shared` 代理槽交给内核分别报 `MOVE_BORROWED` 与 `LOAN_IMMUTABLE`（SPEC-1037）；`inout` 形参移出不再被前置拦截，由内核按 `Root::Exclusive` 直接报 `MOVE_BORROWED`（SPEC-1038）；循环内的分量移出同样投影（SPEC-1009）；嵌套 lambda 的捕获并入外层 lambda，外层体投影时再按 lambda 规则处理内层（SPEC-1010），嵌套 lambda 内的赋值不再由外层拒绝，由内层各自投影判定（SPEC-1039）；lambda 体内以共享捕获为根的字段链赋值由内核按捕获前权限和只读根拒绝（SPEC-1011），以移动专属共享捕获为根的 `&` 实参（名称、字段链为 SPEC-1013，直接下标为 SPEC-1019）与下标、右值不提到局部的直接下标赋值（SPEC-1014）同样；根在 lambda 内声明（体内局部、lambda 形参）的写入由体的投影照普通函数判定（SPEC-1016）；移动专属的 `var` 捕获在体内被直接赋值时外层按独占捕获，体内为 Inout 式独占槽（SPEC-1020）；可变捕获在 lambda 体内的 `&` 实参、字段链写入与直接下标写入按外层权限使用捕获代理或保留只读字段（SPEC-1040、SPEC-1083）；不可变或共享捕获槽的直接赋值先消费右值再经 Copyable 代理槽发 `Op::Write`，在右值无错时由内核按外层权限拒绝（SPEC-1041、SPEC-1083）；未被活跃调用独占保留的 Copyable 跟踪槽作为容器下标读取，以及 `DestructuringMode::Copy` 结构解构读取跟踪槽初值并跟踪不可变解构绑定，均照常投影（SPEC-1042）；lambda 体内借用调用由 `project_lambda_body` 逐项投影与校验，不再在入口前整体拒绝（SPEC-1035）；循环内形成的 lambda 在外层首轮因捕获不可用被拒绝时同样忽略其体的拒绝（SPEC-1012）；循环体内的借用局部（Guide v0.95 R-loop）按作用域出口逐轮关闭，与前端对照（SPEC-1021，取代 SPEC-1018 的前端不支持分类） |
| `crates/lang-cli/src/ownership_shadow.rs`、`unit_build.rs` | 开关、报告渲染与接线；`standard_sources::user_source_ids` 识别用户源码 |
| `crates/lang-cli/tests/ownership_shadow_cli.rs` | 开关真实进程验收 |
| `scripts/loan_kernel/phase2_replay` | 离线宿主测试与语料对照，复用生产投影 |
| `scripts/check_ownership_shadow.py` | CI 门禁（SPEC-0977）：Linux 定向测试作业对全部 git 跟踪的用户 `.ko` 开启开关运行 `kovenc check`，任何分歧、崩溃、报告格式不符或覆盖门禁失败均阻止通过 |
| `scripts/ownership_shadow_fuzz.py` | 随机差分（SPEC-0976，不进 CI）：按种子生成所有权形状组合的函数并对照，失败源码留存复现，范围外按原因计数；被测函数前端不支持时单独计数（SPEC-1018） |

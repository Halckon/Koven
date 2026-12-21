# SPEC-1104：V2 选择闭包合流后的同根冲突来源

> **性质**：变更合同与验收账本 · **状态**：done · **读取时机**：核验共享捕获合流的冲突来源 · **唯一真源**：本片范围和定向证据

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 3 只读所有权影子及离线重放 |
| 批准依据 | 用户要求沿 V2 路线分片推进并复用已有工作 |
| 前置 Spec | SPEC-1098 |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 合同

接续 [A03 选择闭包与 A05 诊断](../../proposals/v2-kernel-roadmap.md)。二选一具名闭包直接共享捕获同一根时，核验选择之后、同步消费之前的冲突来源。按同轮语法、名称、类型和已证明的借用顺序独立推导，保留逐路径原始捕获、结束及调用事实。正式检查只作事后比较。来源不唯一或无法证明时继续退出对照。不改变 Guide、正式诊断、内核语义、E2/E3 或后端。

## 验收

- [x] 复现 SPEC-1098 保留的六个多根反向次序样例及单根换臂，核实真实合流与冲突标签顺序。
- [x] 先红后绿，覆盖换声明、换选臂、移出与独占、多个冲突位置、较早和较晚的其他持有、正常归还及不可达路径。
- [x] 定向回归保留单根和多根轨迹，拒绝侧对齐完整主区间、首错码及冲突来源。
- [x] 新增重排须排除闭包体内借用结果调用导致的形成回滚，用完整正式诊断核验两臂和多根。
- [x] 已有前向选择与仅一臂持有时，排除实际使用了未证捕获的首错，保留其他有效来源和更早错误。
- [x] 保留已证明的借用局部初始化，逃逸首错的形成标签与冲突首错共用未证环境边界。
- [x] 嵌套体逐层交回已证明的初始化调用，同一函数的其他调用仍单独核验。
- [x] 独立复审和合流复核。

## 来源核验

- 正式 [if 检查](../../../crates/lang-frontend/src/ownership_checking/compilation_unit/dataflow/control.rs)依次处理真臂、假臂，分支入口先释放未选捕获。[状态合并](../../../crates/lang-frontend/src/ownership_checking/compilation_unit/dataflow/flow.rs)保留目标已有顺序，追加另一臂独有的借用。[访问检查](../../../crates/lang-frontend/src/ownership_checking/compilation_unit/dataflow/place_access.rs)取首个重叠且冲突的有效来源。两个具名环境都直接共享同一根时，真臂仍持有的第一笔借用在合流后继续优先。两次声明之间形成的普通整根借用也可能排在真臂捕获之前。
- [投影](../../../crates/lang-frontend/src/ownership_checking/kernel_projection/selection/origin.rs)只为原来因来源次序而排除的直接调用增加核验。选择必须在入口块，目标为同轮声明，操作数直接移出或显式独占自有移动专属整根。两臂的调用身份、实参下标、访问模式、根槽、主区间与分支前共享持有次序须一致。仅移除各路径未选的捕获后，各取第一笔有效来源。
- 交出图前，在两臂各有唯一操作的前提下，临时将入口边分别固定到两臂并调用同一内核。恢复原边后才核对两次首错。两条路径都须在该实参上报告 `LOAN_CONFLICT` 且来源分别相符。[组合判定](../../../crates/lang-frontend/src/ownership_checking/kernel_projection/verdict.rs)只在完整图的拒绝精确等于假臂见证时使用内核已给出的真臂拒绝。其他函数不增加两次查询。
- 仅一臂捕获目标根时沿用既有资格。需要上述重排但无法匹配两臂首错、存在字段或派生持有、额外闭包、循环或更早分支时退出对照。回调后对普通借用的独立冲突、闭包体内的更早错误仍由原路径判定。
- [正式闭包形成](../../../crates/lang-frontend/src/ownership_checking/compilation_unit/dataflow/closure.rs)检查闭包体时若产生诊断，会回滚整个环境的捕获。两条外层路径即使拒绝同一调用，也不能证明该环境已形成。[选择入口](../../../crates/lang-frontend/src/ownership_checking/kernel_projection/selection.rs)对两臂复用 [借用结果检查](../../../crates/lang-frontend/src/ownership_checking/kernel_projection/borrow_return.rs)。[借用局部声明](../../../crates/lang-frontend/src/ownership_checking/kernel_projection/borrow_local.rs)核验调用后记录去括号的表达式身份，[闭包体](../../../crates/lang-frontend/src/ownership_checking/kernel_projection/lambda_body.rs)投影成功才交出记录。仅这次初始化调用取得证明。任一臂另有未证借用调用时不提供重排见证。
- 常规次序或仅一臂持有时，只有存在上述未证环境才额外查询一次完整组合判定。首错为 `LOAN_CONFLICT` 时检查其根槽、冲突引用、外层借用开启和实际持有者，且访问位于持有者声明之后。首错为 `CLOSURE_ESCAPE` 时核对实际交付及形成区间。仅在首错引用该未证环境时退出对照。已证捕获、较早普通借用及更早闭包体错误保持原判定。

## 定向证据

- `e4a8b4fa0` 上，两臂根序分别为 `a,b` 与 `b,c` 或 `a,b` 与 `b,a`，真臂声明较晚。消费前交付任一共同根，共六个多根样例及单根换臂均为范围外。加入[首错对照](../../../scripts/loan_kernel/phase2_replay/tests/selected_capture/origin_order.rs)并调整原有换臂预期后，先复现 5 项失败。另在[图测试](../../../crates/lang-frontend/src/ownership_checking/kernel_projection/selection/tests.rs)复制同一臂的冲突操作，重放两次本身不能发现重复。现按操作唯一性拒绝，删去一臂访问或未选捕获结束也会失败。注入后检查入口边保持原状。
- 独立复审发现反向声明的真臂调用 `emit(view(a))` 时，正式 L0164 使真臂形成失败，后续 L0135 的来源是仍有效的假臂。原影子误取真臂。加入完整诊断对照后先复现 `ConflictDiffers`，现核对真臂、假臂及两臂均失败，含直接引用前后、另一个根及分组，分别验证移出和显式独占。另验无需重排的普通选择仍对照。
- 112 份闭包体变体按同轮完整正式诊断复核。修前 24 一致、48 仅前端不支持、24 范围外、16 冲突来源不同。修后 6 一致、106 范围外。含借用结果的环境即使此前选中了相同标签也不作为形成证据。正式诊断码、主区间和标签均未改变。
- 第二轮复核前向声明和异根交付，两个红测分别复现错误的捕获来源和错误的主区间。仅一臂捕获 `b` 且该臂形成失败时，依次交付 `b` 和 `a` 的真实冲突可能只在 `a`。调换交付顺序后，较早的有效冲突仍应命中。额外核对普通借用、仅共享读取及先报 L0164 后出现的闭包体错误。
- 完整诊断复核另 112 份前向声明变体，34 一致、78 范围外，原 6 份来源错配退出。432 份异根与两次交付变体为 92 一致、316 范围外、24 仅前端不支持，原 20 份来源错配和 16 份主区间错配退出。两组的原有一致样例逐份保留，原 48 和 168 份仅前端不支持的样例因引用未证捕获退出。反向声明、入口和捕获组合的结果保持不变。
- 第三轮复核先复现有效 `borrow val saved = view(a)` 被排除、返回选择时使用了已回滚的形成标签。新增两组回归，分别核对透明括号、两臂、其他根、同名实参调用，以及有效和无效环境的声明次序与更早闭包体错误。196 份形成与逃逸变体按完整诊断复核，130 一致、66 范围外。与 #931 相比原有 105 份一致全部保留，其中 21 份从上版的范围外恢复，另新增 25 份一致。
- 第四轮复核将合法绑定放进嵌套同步回调和具名闭包，先复现冲突、逃逸两项被排除。子层继承收集状态，逐层投影成功才按 `ExpressionId` 交回证明。26 份完整诊断对照中，8 份合法绑定恢复一致，2 份对照维持一致，16 份含未证调用的样例仍在范围外，覆盖同层、内外层和并列回调。正式诊断码、主区间和标签未变。嵌套闭包仍不参与两臂重排。此轮复跑下列离线目标中除 `general_control_reachability` 和 `general_carrier_calls` 外的五组，以及前端投影 18 项，均通过。
- 离线 `phase2_replay` 的 `selected_capture`、`general_borrow_locals`、`general_closure_captures`、`general_closure_escape`、`general_control_reachability`、`general_other_borrow_calls`、`general_carrier_calls` 分别通过 31、14、18、7、17、7、4 项。
- `cargo test -p lang-frontend --lib ownership_checking::kernel_projection::` 通过 18 项，`lang-frontend` 库 Clippy 使用 `-D warnings` 通过。均用独立目标目录、`--locked --offline -j1` 和 `CARGO_PROFILE_TEST_DEBUG=0`。CB-01 派生的 324 份组合按正式首错核对，从 318 一致、6 范围外变为 324 一致。另 48 份入口变体仍为 14 一致、34 范围外。

## 独立复评

第四轮嵌套样本中，两组各有 25 份和 12 份从原先的一致退为范围外。逐层交回有效初始化后，独立复评在同一批输入上确认这 37 份全部恢复。第一组 640 份中有 64 份未通过解析，其余 403 份一致、173 份范围外。第二组覆盖同名遮蔽、两层绑定和未证调用，71 份一致、65 份范围外。另验历轮 31 份对照，20 份一致、11 份范围外。正式诊断码、主区间和标签均未变化。重跑来源顺序 12 项和入口边恢复 1 项通过。

[CLI 回归](../../../crates/lang-cli/tests/ownership_shadow_cli/captures.rs)另锁定一份前向声明反例。关掉影子时，正式检查先报 L0164，后续 L0135 指向仍持有的另一环境。开启影子后保留相同退出码及全部正式输出，只增加此函数范围外、零分歧的报告。

## 合流

- 源码提交 `b3ebb85dd`，与 SPEC-1103、1105 和 1106 的联合验证基于 `bb85d77df`。合流对照重新核实 324 份同步输入、36 份直接返回、48 份选择入口、196 份形成和逃逸、两组嵌套样例，原有一致结果均保留。另取 36 份同步、12 份返回和 16 份下标原件对比 CLI，逐份核对退出码、标准输出及全部正式诊断。
- 前端投影 18 项通过，过滤 1,289 项。借用来源和 Map 31 项、CLI 影子 28 项均通过。离线选取 `b04`、`b05`、`b06`、`resource_trace`、`call_diagnostics`、`source_cleanup`、`general_closure_captures`、`general_closure_escape`、`general_lambda_bodies`、`general_borrow_locals`、`general_control_reachability`、`general_same_call_reservations`、`selected_capture` 和 `loop_callback`，共 332 项通过，零忽略和过滤。相关目标严格 Clippy、工作区 `cargo check --locked --workspace --all-targets`、格式与尺寸门禁通过。合流固定语料见 [SPEC-1105](1105-v2-loop-callback-lifecycle.md)。

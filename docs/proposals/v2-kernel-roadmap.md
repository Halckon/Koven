# Koven V2 实施路线与切换条件

> **性质**：非规范工程候选 · **状态**：未启用 · **读取时机**：协调 V2 与 V1 的开发顺序、评估下一批离线实验或生产接管时 · **唯一真源**：本页维护建议的批次、依赖和停止条件

**先核对调用的真实求值路径，再追踪每个值的交付和清理。** 现行前端继续给出诊断和降低事实。离线图能否节省维护工作，取决于后续消费者能复用哪些已验证的事实。

## 当前进度

| 阶段 | 已核对的结果 | 还缺什么 |
|---|---|---|
| M1 接管可行性 | 影子基线、已知排除项、形式化与有界验证范围、真实图、CLI 测量及两轮无重叠主干归因窗口均已登记 | 新窗口（`c073a0695..d44eb19cd`，31 笔）严格跨层占比 6/29（20.7%），但 Refine 内部 AST 准入分派占 17/29（58.6%），净收益重心在 R01–R04 而非仅诊断切换 |
| M2 独立判定与资源生命周期 | 调用、条件交付、共享捕获多个根的二选一闭包和单层循环的资源实例已有离线对照，CB-02 还核对了四轮条件交付和同步回调。双根样例已在实际 SSA 上逐边验证 | 正式动作缺少所选环境结束和动态轮次。跨轮别名、间接回调、复杂控制流及普通独占借用的结束仍需验证 |
| M3 正式接管 | ADR-0050 仍为提案，当前正式诊断及传给后端的事实均来自现行前端 | K01 决策、首批能力的对等验证和回退演练 |
| M4 标准库与语言扩展 | 集合读取与 ABI 有隔离实验 | 未切换正式实现，后续能力分别受语义、布局和生命周期合同约束 |

截至 [SPEC-1118](../archive/specs/1118-v2-borrow-local-and-field-element-writes.md)（继 [SPEC-1111](../archive/specs/1111-v2-indexed-field-root.md)、[SPEC-1114](../archive/specs/1114-v2-direct-indexed-root.md) 与 [SPEC-1115](../archive/specs/1115-v2-element-assign-revisit-root.md) 之后），[固定语料门禁](../../scripts/check_ownership_shadow.py)覆盖 833 个用户文件。2,398 个函数中 2,396 个一致，2 个范围外。选择闭包的 `escape` 与 `probe`、跨线程移动捕获（[SPEC-1067](../archive/specs/1067-v1-thread-capture-shadow.md)）、字段链与直接名称根连续下标读取、独占捕获区间、直线元素赋值重访目标根、借用局部元素冲突码及字段链根元素赋值均已进入对照。剩下的 `scan` 把 Map 借用结果用作迭代来源，`view` 从 inout 来源返回借用，正式前端均报告 L0164。另有 109 个文件未比较、21 个无报告，4 个带报告的文件以 2 退出，包括 CB-02。固定语料的零分歧不能外推到任意程序。

[SPEC-1073](../archive/specs/1073-v2-field-call-order.md) 固定的 304 份同调用样本中，字段复制按求值位置读取后，一致数从 249 增至 279。[嵌套访问](../../scripts/loan_kernel/phase2_replay/tests/general_field_arguments/nested.rs)又补上 24 份。[带下标的借用返回](../../crates/lang-frontend/tests/ownership_borrow_origins/indexed_fields.rs)补上最后 1 份，局部初始化的字段借用冲突 L0135 先于返回来源错误 L0162。该组 304 份均能核对首错。跨语句持有的 27 份样本中，原有 15 处诊断码分歧消除。多级字段另验 240 份，均能核对正式首错及冲突来源。

## M1 可行性结论

以 `main@c073a0695` 为起点。按 [ADR-0048](../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) 维持 Phase 3 只读影子。接续 `work/adr-0049-shadow-diag-span@1979b234a` 的两笔提交。另一条 V1 线已使用 ADR-0049，接管草案移到 [ADR-0050](../adr/proposed/0050-lang-frontend-kernel-production-takeover.md)，仍待决策。

| 线 | 第一批交付及证据 | M1 评审时建议的后续工作 |
|---|---|---|
| A01–A04 影子 | [对照口径](../architecture/ownership-kernel-shadow.md)与[覆盖门禁](../../scripts/check_ownership_shadow.py)。原 817 个用户文件中 2,342 个函数，2,332 一致，10 个范围外。新增可证明的借用返回错误来源、完整主区间、诊断码及冲突来源对照 | A05 在同一声明上补多错、标签角色与顺序。A06 随 B05 和 B06 核对每条路径的资源实例 |
| B01–B03 所有权图 | [IR0 归因和映射](ir0-ownership-graph-draft.md)。近期 25 笔修复中 4 笔可能受益，剔除只改影子的 17 笔后是 4/8。新样本不足以证明生产迁移净收益 | B04 复用现有 IR1 和投影做离线对照。与下一个无重叠的主干窗口交叉核对 |
| C01–C02 证明 | [T1–T6 账本](offline-kernel-formal-verification.md)。原终止界忽略持有槽，14 块的反例需要 50 次处理，旧界为 42。已补模型、有限范围穷举和故障注入 | C03 核验分支、回边和提前返回上的析构动作及路径完整性 |
| D01–D02 性能 | [实际投影和进程测量](../../scripts/loan_kernel/phase2_replay/README.md)。2,283 个可读单图中，块数 P99 为 20，最大 196。三组 CLI 开关测量的区间都重叠 | D03 先定位大图及小函数批量开销，同一构建配置配对复测后再选择优化 |
| E01 标准库 | [集合、视图和文本清单及 E02 原语候选](v2-stdlib-boundaries.md)。可空层级、移动专属诊断和可变接收者仍有差异 | 仅对非空 Copyable 的 getOrNull 做内部等价实验，优先保留外部契约 |
| F01 ABI | [内存模型依赖及 F02 调用合同](v2-abi-dependencies.md)。类型证据不完整时，离线属性模型仍可能给出过强结论 | 固定调用目标、参数模式、布局依据与资源交付，先补缺证据时拒绝推断的反例 |

**M1 保留一项未满足的条件。** [历史窗口](ir0-ownership-graph-draft.md)中潜在可避免的修复占 36/56，首轮复核为 4/25（非影子 4/8）。第二轮无重叠窗口 `c073a0695..d44eb19cd`（205 笔非合并提交、31 笔样本、29 笔非影子）严格跨层口径为 6/31（非影子 6/29，20.7%），但 Refine 内部 `refine/subset` AST 准入与构建分派高达 17/29（58.6%，合并计入达 23/29，79.3%）。这说明仅切换 Phase 3 诊断不足以覆盖迁移成本，真正收益取决于后续 R01–R04 能否让 Refine 消费已检查图以削减 AST 准入分支；修复笔数仍不能直接换算为节省工时，须继续对照净维护成本后再评审 K01。

## M2 从同一源码验证所有权和清理

**B04 复用两笔修复的测试输入。** 从 [隐式接收者转发](../../crates/lang-cli/tests/receiver_borrow_return_cli.rs) 的 `generic_receiver_borrow_return_runs_in_single_and_project_modes` 和 [安全属性访问](../../crates/lang-cli/tests/native_cli/time_and_math_props.rs) 的 `safe_call_extension_properties_short_circuit_and_evaluate_receiver_once` 取出三段源码。以单文件运行 `kovenc check`，主干和 SPEC-1083 各有 12 个顶层函数一致。用[投影测量工具](../../scripts/loan_kernel/phase2_replay/examples/measure_projection.rs)按声明起点复核两个版本，第一段的 12 个成员方法均未独立计入，后两段的 8 个函数都没有跟踪槽。四个直接读取属性的函数各只有一个块、零条边。

在 [B04 重放](../../scripts/loan_kernel/phase2_replay/tests/b04.rs)中，三份输入逐个核对 4、6、2 个顶层函数和第一份的 12 个成员方法。[构图器](../../scripts/loan_kernel/phase2_replay/tests/call_graph/project.rs)沿语法产生求值步骤，[校验器](../../scripts/loan_kernel/phase2_replay/tests/call_graph/verify.rs)独立按源码区间和同轮的名称、类型事实核销步骤与边。换一轮分析，即使源码相同，原图也不能作为证据。布尔短路已区分求值与跳过右侧的两条边，保留嵌套短路、实参次序和条件回边。若右侧为直接一元调用，可对照两条路径上的交付与清理。短路结果可直接丢弃、用于不可变布尔局部的初始化，也可直接或经紧邻局部控制分支。常量单元、间接调用、闭包和未支持的控制流继续保留在实验范围外。

| 原修复及当时的分派位置 | 离线图可核对的共同事实 | 尚需保留的工作 |
|---|---|---|
| `dc9a27f5a` 的隐式 `this`。前端的 `borrowed_call_implicit_this`、Refine 的借用返回准入和槽位生成各自处理接收者 | 核对隐式 `get()` 的接收者来源、实际方法和声明区间，调换同签名目标须失败 | 借用来源是否合法、接收者占哪个 ABI 槽、单返回块能否降低仍需分别证明 |
| `93fa35261` 的安全扩展属性。类型检查决定结果类型，Refine 的准入和构建各有 `safe_extension_property` | 核对接收者只求值一次，只有非空路径调 getter。互换两条边或漏掉求值须失败 | 类型与受信来源、可空包装和实际调用仍由原阶段负责 |

两例都新增了独立校验和故障注入，尚未移除任一生产分派点。下一步以消费者实际省去的检查和新增适配作比较，不能把表中位置数折算成已节省的工时。

### 已核对的范围与缺口

| 对照 | 可以验证 | 仍缺少的证据 |
|---|---|---|
| [A02 返回来源](../../crates/lang-frontend/tests/ownership_borrow_origins.rs)与[控制流](../../scripts/loan_kernel/phase2_replay/tests/general_control_reachability.rs) | 同类型构造、纯字符串和自有结果直调的局部来源，具名转发、完整区间、短路和穷尽路径。直接返回调用可在来源旁共享读取顺序容器元素，并核对局部初始化时的字段借用和移出次序。B04 另核对根、下标、元素与形参绑定的身份和次序 | 以元素为返回来源、借用别名、含临时转换的局部来源以及捕获结束后仍有普通控制流访问的路径需进一步证明 |
| [同调用字段访问](../../scripts/loan_kernel/phase2_replay/tests/general_field_arguments.rs)和[分量移出](../../crates/lang-frontend-kernel/tests/component_moves.rs) | 核对跨语句持有、同调用实参与嵌套求值的冲突次序。按声明路径区分前缀和深层兄弟字段，字段移出失败保留根 | 多层嵌套、需要转换的内层结果、混合下标与字段的来源、嵌套赋值与跨轮恢复仍有边界 |
| [元素访问](../../scripts/loan_kernel/phase2_replay/tests/general_element_access.rs)与[根能力](../../crates/lang-frontend-kernel/tests/element_access.rs) | 同调用下标重叠、根可用性、右值消费、写入和捕获冲突。两份既有顺序容器输入都能对照 | 跨层调用的元素分离、分支右值重访目标根、深层兄弟借用下的嵌套字段元素赋值及借用转换仍缺证明。整根赋值与变异成员分别验收 |
| [A03 选择闭包](../../scripts/loan_kernel/phase2_replay/tests/selected_capture.rs)与[A04 转交](../../crates/lang-cli/tests/ownership_shadow_cli/captures.rs) | 按布尔臂保留多个根的直接共享捕获，区分未选环境释放、同步实参归还、零至多次回调和非法返回。局部 move 和共享回调另有执行对照 | 正式动作未发布所选环境的动态来源和结束点。带派生借用的冲突来源、任意跳转、间接转发及持有式实参的原生构建仍待验证 |
| [A05 诊断](../../scripts/loan_kernel/phase2_replay/tests/call_diagnostics.rs)和 [B05 借用](../../scripts/loan_kernel/phase2_replay/tests/b05.rs) | 直线调用中的多错顺序、标签、实参槽、交付、接收者预留与激活。[持有借用](../../scripts/loan_kernel/phase2_replay/tests/general_borrow_locals.rs)的调用另按源码顺序核对首错与最早冲突来源。跟踪声明与槽逐一对应。单个具名条件的两臂分别检查按值交付，同臂重复交付核对 L0131 及两个来源 | E2 两张表只各自证序，普通独占实参等仍有未发布的结束动作。未跟踪的复制只有 E2 对照 |
| [B06 清理](../../scripts/loan_kernel/phase2_replay/tests/b06.rs)和 [A06、C03 资源路径](../../scripts/loan_kernel/phase2_replay/tests/resource_trace.rs) | 同轮逐块核对实际声明、实参及根。逐路径核对互斥交付、提前返回、覆盖、逆序释放与清理标志。具名条件、两个短路运算符及短路控制的真臂各验两条实际路径，单层循环另按构造点与轮次核对交付及清理 | 普通具名析构表不提供动态轮次。条件消费原件仍延后。显式空假臂加返回只在一种声明顺序下通过原生对照 |
| [D03 判定](../../scripts/loan_kernel/phase2_replay/README.md)、[E02 集合](v2-stdlib-boundaries.md)和 [F02 ABI](v2-abi-dependencies.md) | 影子判定已去掉输入复制。隔离副本对照顺序容器读取，原生项目核对同名泛型调用的实际目标、资源交付、返回和析构 | 未证明 CLI 提速。可空泛型读取和通用 ABI 迁移仍有独立前置 |

普通影子允许内核拒绝匹配同一函数的任一正式诊断。[调用首错回归](../../scripts/loan_kernel/phase2_replay/tests/general_borrow_locals.rs)另取正式列表的第一条，核对主区间、诊断码和冲突来源。移动借用根、交付已借出的自有根以及读取已移出根分别验收。接收者预留和迭代来源须保留到各自的结束点，不能用普通共享借用替代。

[整根替换的首错](../../scripts/loan_kernel/phase2_replay/tests/general_field_arguments/assignment.rs)按右值实际求值、目标冲突的顺序核对。借用字段后给整根重新赋值时，原先有 6 份样本把右侧调用或分支的错误标到目标上。修复后原组 84 份中 82 份一致、2 份仍在范围外。右值内形成的闭包只纳入实际检查过的体。联合路径恢复不能把下一轮的拒绝提前到首轮。

[条件清理准入](../../scripts/loan_kernel/phase2_replay/tests/call_cleanup/prepared.rs)单独核对普通检查延后后的 `prepared_resource_refine_view`。先声明条件根时，显式空假臂与公共返回能获得准入。交换声明后，[前端规划](../../crates/lang-frontend/src/ownership_checking/compilation_unit/dataflow/drop_planner/partial_resource.rs)首先检查的是两臂都保留的根，无法构成相同凭据。普通检查可能只发布无条件根的清理，也可能没有动作目录。

[双根原生样例](../../crates/lang-codegen/tests/fixtures/prepared-partial-resource/two-roots.ko)已接入[逐路径对照](../../scripts/loan_kernel/phase2_replay/tests/resource_trace.rs)和[后端测试](../../crates/lang-codegen/src/ssa/lower_frontend_resource_deinit_tests_prepared_partial_resource.rs)。真臂把 original 交给 sink，调用方只清理 unrelated。假臂保留两个根，按 unrelated、original 的次序析构。测试沿 SSA 的两条边追踪实际实体，避免把已交付路径上空槽的清理计成第二次析构。此证据限于该准入形状。[单层循环](../../scripts/loan_kernel/phase2_replay/tests/resource_trace/iteration.rs)另按调用位置、实际声明和本轮根检查交付与清理。交换同型根、重复清理或篡改标志写入都会失败。该实验只检查直接调用，尚未延伸到间接回调和 SSA。

[CB-02 循环回调](../../scripts/loan_kernel/phase2_replay/tests/loop_callback.rs)复用原有 Ticket 样例，分别以不同跳转参数执行四轮离线重放。偶数轮共享读取后由调用方在继续或普通回边处清理，奇数轮交付被调方，在其返回前清理。25 行预期输出逐字节一致。正式检查保留一处资源生命周期延后，没有发布普通析构，尚无该原件的原生执行证据。

[短路交付样例](../../scripts/loan_kernel/phase2_replay/tests/call_cleanup/short_circuit.rs)仅在 `&&` 左侧为真或 `||` 左侧为假时执行右侧。独立表达式和推断类型的局部交付 unrelated，显式布尔局部的变体改为交付 original。执行路径只清理留在调用方的根，跳过路径先释放 unrelated 再释放 original。六份输入的正式检查各发布一次交付，未发布普通清理，也未获得专用准入。

[短路条件直接控制 if](../../scripts/loan_kernel/phase2_replay/tests/resource_trace/guard.rs)时，右侧交付 unrelated，真臂另交付 original。右侧函数直接返回布尔字面量，配合两种运算符组成四份输入。按形参值与实际交付独立确定两条可达路径，再按构造位置核销每个资源。清理计划保留四条结构路径。正式检查各有两处静态移动和两处延后，无普通析构或专用准入。[经不可变局部保存](../../scripts/loan_kernel/phase2_replay/tests/call_graph/guarded.rs)另验八份显式或推断 Boolean 的输入。局部读取须指向同一声明，改变基本块编号不改变交付次序。额外赋值、别名、动态返回值和嵌套条件仍在范围外。

[多根捕获与选择入口](../../scripts/loan_kernel/phase2_replay/tests/selected_capture/entry.rs)的 324 份同步样例均能核对。此前 6 份反向声明的冲突已由[两个选臂的独立首错](../../scripts/loan_kernel/phase2_replay/tests/selected_capture/origin_order.rs)证明来源。若闭包形成可能回滚，已失去依据的捕获不能作为冲突或逃逸的来源。按同轮表达式身份区分嵌套回调中已证的借用局部初始化与其他调用。另有 36 份直接返回样例，使用和形成区间均一致。选择入口同时核对图可达性及同轮前序语句的正常出口。48 份入口样例中有 14 份可达冲突一致、34 份范围外，后者包含修复前误拒的 22 份。正式动作表仍未发布所选环境的动态结束点。

### 准入顺序

1. **B04** 沿用 [Phase 2 重放](../../scripts/loan_kernel/phase2_replay/tests/general.rs) 和 [结构校验](../../scripts/loan_kernel/ir0_graph.py)，先用直线、分支、循环、隐式 receiver 和安全成员样例固定声明、实参求值顺序与源码区间。每轮关联同一个 Unit、解析后的声明和所选调用目标。删掉一条边或替换同签名目标必须能被发现。范围外、内核无效和未执行单列。
2. **B05、B06** 在 B04 之后并行。B05 将复制、移出、借用开始、激活与结束显式落在操作或边上。B06 从[已有清理用例](../../scripts/loan_kernel/phase2_replay/tests/source_cleanup.rs)扩到替换、条件析构、提前退出和回边。每次初始化独立编号，逐条验证旧值被消费或释放一次，替换后的值单独追踪。
3. **A05** 在 A04 和 B04 后检查诊断。**A06** 在 B05 和 B06 之后对照资源轨迹。**C03** 在 B06 之后验证清理路径。参考侧独立从已解析的名称与类型产生结论，之后再与同轮 E2 事实、E3 动作对照。检查接受与拒绝两侧，交换参数、删掉借用结束、漏清标志、改变析构顺序均须被对应检查发现。漏检、未解释差异和必测输入退回范围外都阻止切换。
4. **D03、E02、F02** 可随各自证据推进。性能以实测瓶颈立项。集合与 ABI 保持单独实验边界，不增加当前流水线依赖。
5. **K01** 在 M1 有充分收益证据且 B04 通过后评审。M2 要求拟切换范围内能独立生成并验证判定和资源生命周期。新 ADR 或获明确批准的 Spec 需写清首批资格、兼容策略、回退与退出条件。

## M3 接管按能力和消费者分开验收

| 顺序 | 硬前置 | 切换边界 |
|---|---|---|
| K02 | M2、K01 获批、对应 V1 语义稳定 | 仅白名单内的直线局部与整值移出。CLI 和 LSP 共用判定，旧路径可回退 |
| K03、K04 | K02 | 共享借用、独占借用和 inout 与 if、when、提前返回分开验收 |
| K05、K06 | K05 依赖 K03，K06 依赖 K03 和 K04 | 字段、元素、借用返回与循环、跨轮借用分开验收 |
| K07、K08 | K07 依赖 K03 和 K05，K08 依赖 K05–K07 | 先核对捕获、环境和逃逸，再覆盖复杂资源、泛型和组合控制流 |
| R01 | K02，另需批准 Refine 入口 | 离线试点只消费已检查的图，不改生产细化路径 |
| R02 | R01 | 独立 SSA 校验之外，另验调用身份、资源实例和翻译保真 |
| R03、R04 | K08、R02 及 E2/E3 边界稳定后才可 R03，R04 还须完整回归 | 全面切换前保留原路径，验证回退。没有旧消费者且等价性验收闭合后才移除旧检查器和迁移代码 |

[原演进次序](evolution-13-implementation-roadmap.md)要求图的生产引入与细化层迁移错开。这里将可提前的 R01 限定为隔离实验，正式切换仍等 K08 与证据齐备。迁移期 Facts 仅供对照与既有消费者使用。[J27–J30](evolution-08-compiler-ir-escape-simd-selfhost.md) 的目标是 Refine 读取同一个已检查图，避免再维护一份永久镜像。任何改变 [ADR-0032](../adr/accepted/0032-ownership-refinement-layer.md) 的切换都须另行决策。

## M4 标准库与语言扩展

- E03 验证 List 与 MutableList 的泛型借用和存储，E04 的 Map 与 MutableMap 另需哈希及相等性合同。E05 验证 String 与 Array 的布局和内存模型。编号仅用于标识实验方向。[U2 实际替换](v2-stdlib-boundaries.md)须先具备 U1、L4、条件实现和标准库分层，定长 Array 先于只读 List 和可增长的 MutableList。
- F03 在 F02 与 SSA 接口稳定后实现通用 ABI 降低。F04 还需 C ABI 与 unsafe 合同。F05 依赖来源与生命周期证明。F06 的动态分派同时需要布局、调用和生命周期。
- F07 挂起帧变换和 F08 编译期求值都依赖 IR4 之后的 IR5 已检查图，还需分别约定挂起与求值语义。F09 的自动向量化先验证 U0 别名证据和后端效果，显式向量表示还需 U1 和独立 ADR。这些能力和自举分别立项。新增语义先启用对应 Guide。它们不阻塞 M1–M3。

## 合流与 V1 对接

- 每批先核对远端 main、开放 PR、工作树差量和已经合入的等价提交。主干经 [#930](https://github.com/Halckon/Koven/pull/930) 前进到 `358a87e98` 后，SPEC-1045 用于 NET3 解析超时。V2 首批影子对照在 `d3b864f28` 合流时改记为 [SPEC-1083](../archive/specs/1083-kernel-shadow-readiness.md)，原提交 `902eb16ee` 的内容及验收结论保留。
- [#931](https://github.com/Halckon/Koven/pull/931) 首次汇集 18 份 Spec。后续的 `e4a8b4fa0` 新增 4 份切片和 23 个 Rust 文件的差量。以下两组预演都以此为基线，分别从此前的冲突处理方案重放，已用 5,901 份源码及相关构建输入核对受测副本。两条 V1 分支未互相叠加。
- [#922](https://github.com/Halckon/Koven/pull/922) 的 `5dd93b999` 与 V2 共改 6 个代码或脚本文件，3 个文件有 5 处冲突。复用 [SPEC-1058](../archive/specs/1058-v2-call-evaluation.md) 和 SPEC-1073 的合流方案，保留 `BorrowOperand` 及 Map 直传形状核验。仅叠加该版本的前端差量，借用来源 28 项和 Map 6 项通过。
- [#929](https://github.com/Halckon/Koven/pull/929) 的 `6cec3a71d` 与 V2 共同祖先为 `358a87e98`，共改 17 份代码，9 份有 27 处冲突。复用 [SPEC-1089 的预演](../archive/specs/1089-v2-assignment-evaluation.md)并在隔离副本核对新增差量。字段实参 29 项、跨线程交付与闭包组合 10 项、选择环境 19 项通过。未在合流副本执行 CLI、LLVM、原生或远端 CI。正式合流时须按新提交复验、合并 Spec 库存并用 `scripts/gen_spec_dag.py` 重建依赖图。
- [#931](https://github.com/Halckon/Koven/pull/931) 后续在 `bb85d77df` 汇合 SPEC-1103 至 1106。以 5,910 份源码及构建输入重放上面的两个版本。#922 仍有 3 个文件 5 处冲突，前端两目标 34 项通过。另从同一提交补入两个编译测试所需的 CB-03 原件，库投影 18 项通过，过滤 1,297 项。#929 有 9 个文件 28 处冲突，需保留嵌套闭包的递归槽位计数。嵌套体分层存储后，只统计外层闭包会误让嵌套捕获参与重排。隔离副本补查直接子体，原反例恢复范围外，5 个重放目标 79 项和库投影 18 项通过，过滤 1,289 项。两份组合未纳入 V2 分支。
- 六条线按依赖在独立工作树推进，主线维护接口、复核和账本。先在本地合流，累积同一目标的主要功能与反例后再发合并 PR，避免每个子任务单开 PR。CI 由轻量子任务跟进，开发线继续下一片离线工作。
- 切换前按[宿主策略](../development/ci-host-policy.md)核对最新候选及独立门禁。日常按变更选测，完整回归留给退役和发布条件，Linux 单宿主结果不能代替发布验收。

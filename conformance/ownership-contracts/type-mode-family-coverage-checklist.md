# E2/E3 类型能力族专项覆盖核销清单

> **性质**：非规范回归与待核销索引 · **状态**：in-progress · **读取时机**：类型能力族覆盖对账、E2/E3 分派及 D10 路由复核 · **唯一真源**：本页类型能力族专项及下方有限矩阵的证据和核销状态

2026-12-31 专项审查：区别 `Int` 等 Copyable、`String` 等非可观察析构 MoveOnly，以及带可观察 deinit 的 MoveOnly 资源三类能力；`Long`、`Float` 是 Copyable 的代表性补验，而非新增语言类型。以 [Guide 10](../../docs/guide/10-ownership-borrowing-drop.md) 为语义依据。本表与 [所有权回归索引](coverage-checklist.md)、[残余组合核销](residual-composition-checklist.md)、[E3 路由账本](../refine-extended/coverage-checklist.md)、[D10 退役登记](../../docs/architecture/unit-retirement-blockers.md) 交叉引用，不重计原有分母、不启用任何 Spec/Guide、不扩大 ABI。

## 基线、证据与核销要求

- 文档登记基线：官方 main `927d06212880fb970bec43fab818e0585d9dc17c`，tree `799ac32d0091e956490cc87b98362c39091ea2c3`。本次文档提交不运行任何构建、测试或 CI。
- 下述两份实际回执复用的是普通非 feature 的 main `9d6c1adc6566453f68b259eb042e9a9483530e1a`，tree `bcb8c24252436884e3e550f451e8efcbd17ceda9`，编译器 SHA-256 `ff23b501c2976e0aa878479996193b8c1c9eb222f8c585b4bbc6e006b6983fcc`。回执目录名中的 78b3 不是其编译器提交。不能视为 927d 重新验收。
- `BASE`：已存在的历史切片及测试；`STATIC_GATE`：源码局部谓词或入口限制（不能据此推断完整实现的拒绝或路由）；`PROBE`：待补验；`FAIL(stage)` / `PASS(stage)`：已在固定身份上实际观察到的该阶段结果；`NARROW`：明确有界（区分原合同边界和用户批准实施）；`OBSERVED`：记录观察，不等于通过验收。
- check、build、native、普通 Refine 路由、SSA/LLVM 验证及物理清理是不同证据。native 成功不证明走 Refine；仅有某家族 matcher 的静态限制不证明走 Compatibility。相同源码的单文件 / 实际分文件 Project 结果分别记录；不能用同类型替代实际来源身份。
- 专项有限清单按优先级分派：P0 只修真实确认的合同缺口；P1 先复用历史 fixture / 实施，再对同一合同做能力类型替换与路由/物理证据补验；P2 有意有界的合同仅做对账，不默认扩展。源、设计、评审可并行，本机实际构建/测试单执行器串行，已有回执不无条件重跑。实际源身份或统一入口变化再复验。

## 优先级清单

| 条目 | 优先级 | 范围 | 当前证据与剩余工作 |
| --- | --- | --- | --- |
| TM-01 | P0 | noncapturing `move () -> T`，直接或一跳 own 形式参数交付 | `PASS(check)` 16/16；Int 4/4 `PASS(build/native)`；Long/String/Resource 12/12 `FAIL(build)`。用户批准窄返回合同；后继严格切片实际通过（见 CL01），已随 [#1032](https://github.com/Halckon/Koven/pull/1032) 合入 official main `811f490f`，原旧失败保留。 |
| TM-02 | P1 | 临时拥有 Result 的 Borrow 实参 | `PASS(check/build/native)` 8/8；`STATIC_GATE` 已定位，后续本地 7d5 严格 8/8 实际通过，待 #1032 正式交付；不宣称整个 Result 家族已通过。 |
| TM-03 | P1 | factory Array 借用元素及退出路径 | `PASS(check/build/native)` 8/8；后续本地 c52 严格 8/8 与邻接2实际通过，待 #1032 正式交付；见 L02。 |
| TM-03b | P1 | 泛型 nullable / container 同形能力代表 | `BASE` 已有 Int 与资源原生切片，本地有界同形 Long/Float/Resource 18 次严格 R；String 六次严格 R、原生 Array 双入口及纯改名对照已补齐（固定身份见当前增量），待正式交付，不重复运行。 |
| TM-04 | P1 | 深层借用投影与 Map 字段读取 | `BASE` String 路径；`STATIC_GATE` Map 键、值的特定类型谓词；只核对同形替换，BR-X04 独立工作复用。 |
| TM-05 | P1 | 条件清理与真实析构 | `BASE` SPEC-1576；P0-03/P0-04 的来源、退出及清理证明独立，补验与当前线衔接，不重复实施。 |
| TM-06a | P1 | 非尾部 borrowed callback 转发、结果能力 | `BASE` RCB07 Int 有界场景；历史 Long/Float 四次缺凭据；本地 d278 严格七个 CG selector、Long/Float 双入口原生已实际通过，见 CL04；待正式交付，RCB08 独立。 |
| TM-06b | P2 | retained Map choice 的固定键值及 Unit 返回 | `NARROW` 已批准的固定合同，对账而非 generic callback 扩展。 |
| TM-07 | P1 | 具名、消费者和接收者借用凭据 | A：eb684 固定具名 lender 的 Long/Float 两布局四次普通 SSA/LLVM 通过，caller/callee 均 C，真实 FE 结束/清理但 protocol3=Unsupported、named receipt 0；待窄凭据与 Refine，其他 consumer/receiver 仍先补验。 |
| TM-08 | P2 | Copy-snapshot relay、具体 owning identity 等有意限定合同 | `NARROW` 仅既定合同；不列为该专项确认缺陷、不自动扩展。 |

## 固定实际回执

### TM-01：历史实际构建缺口

回执标识 `e23-p0-d10-focused-78b3e4d13e7a-actual-20261231-142835`：

- identity SHA-256：`f74e2249fc2bac92299a4c28cd921a77e44146f0bf27ff966deb8888bb2e1fb7`
- results SHA-256：`c8fcbbccbd4eda5a45203178919227a654946e23a89e68c34715af3c0a6d590e`
- raw SHA-256：`1838e514f836c17b1d0eee799fe9a37445bede0cbf19dc7157ab7cdc069531e6`

原始 direct / relay 各四个程序，每个单文件及 Project 各一次。Int、Long、String、fresh Resource 均通过 check。Int 两形态各双入口 build/native 均成功，精确 stdout 为 `21\n20\n`。其余十二次构建为 UnsupportedSource / UnsupportedNode，单文件退出 2、Project 退出 1，无 ICE、无产物，不存在原生通过结果。Long/String/Resource 预期分别为 `21\n20\n`、`fresh\n20\n`、`21\n20\ndrop 21\n`；Float 本批未测。

用户 14:30 批准仅上述直接和一跳、不捕获、零参数、一个 own callable 形参的窄返回合同。已有 [CLI 回归](../../crates/lang-cli/tests/project_cli/v1_refine_acceptance/thin_owned_move_callback.rs) 复用。实际源码边界是 FE `drop_planner/pending_call/thin_owned_delivery.rs` 的类型谓词及 CG `unit_plan/callable_instances/thin_owned.rs`、`refine/thin_owned.rs` 的物理形参与体认证。以实际同一 T、真实 Invoke / DirectCall、同一返回 ValueId 及实际调用方 owner 为依据。终点一次 callable 清理且返回同一结果；转发无提前析构、准确绑定目标；返回资源在调用方恰好一次 deinit。负控包括同型值替换、错误目标、缺失/重复清理、错误 ABI 类型、捕获/非调用/多跳/逃逸。只在既定物理表示及凭据下扩展 Copyable、String 或 fresh Resource，不打开未知泛型、Unit/Nothing、存储、捕获、容器或通用 ABI。此与已有 scoped-owning ABI 不是同一项。

### TM-02 / TM-03：历史原生回执（后续严格路径见上表）

下述原回执及当时拟定的严格核验条件作为历史记录保留；已补齐的严格切片见优先级表，不能据此再派重复工作。

联合回执 `e23-p0-d10-focused-78b3e4d13e7a-actual-20261231-142954`：

- identity SHA-256：`518b15640f7e3fa9140e7fd41050147e77fd2576204b84b93eca9acc8133e10f`
- results SHA-256：`42ac5b6276b9ef370cf2d02b3eb7ad238b9f90efdca6b6bfbf48a08a56c35c29`
- raw SHA-256：`1ca45cab56711592ce0d65549f4d68fbedfeeffe38ed3d0a570fb876fb28439d`

共八个原始程序、各双入口，16/16 check、build、native 精确输出且 stderr 为空。其中 TM-02 四个 Result 用例和 TM-03 四个 Array 用例各 8/8，不能重复计为两组 16/16。该回执未记录严格 Refine 路由和物理 SSA 证明。

- **TM-02**：result-long、result-float 的输出 `ok\nerr\n`；result-string 输出 `ok text\nerr text\n`；result-resource 输出 `ok A\ndrop 7\nerror A\nok B\nerr B\ndrop 8\n`，覆盖 Ok 和 Err 资源载荷及两 tag。资源例打印分支字面量，不等于借用其资源字段。FE `drop_planner/call_loan_end.rs::observes_owned_result_argument_return` 和 `cleanup_receipts.rs::collect_direct_call_ends` 及 CG `refine/subset/result_temporary_borrow.rs::completed_result_temporary_borrow` 是局部静态边界。复用 [N08 普查](../../crates/lang-codegen/src/ssa/unit_lower/compatibility_census/n08_main_temporary.rs) 的普通最终入口及真实单文件、分文件来源；逐例断言 producer 的实际调用结果、RootPlace、Shared BorrowBegin、consumer 实际调用、CallReturn BorrowEnd、同一 owner 唯一 Drop，按实际载荷区分 SharedTaggedPayloadLoan / carrier 的清理。保持已有具名、计算及有副作用 producer 边界。已有 prepared 专项测试不等于本四例通过普通入口。
- **TM-03**：array-long、array-float、array-string 均验证 `make\nvalue\nmake\nvisit\nbreak\nmake\nvisit\nvisit\nexhausted\n`；array-resource 在各真实出口还有可观察析构。复用 [factory Array 普查](../../crates/lang-codegen/src/ssa/unit_lower/compatibility_census/factory_array_formal_return.rs) 的已证 Int 严格路径、provider 身份及实际退出点，保持 authored return/break/continue/exhaust。Continue 仅结束本轮活跃元素借用，保留 provider/source；其他出口若有活跃元素借用先 EndElement、再 FinishProvider、EndSource、唯一 Drop 同一 owner。自然耗尽的 false 条件来源及 CFG 单独断言，不伪造元素析构顺序或移动出 Borrow。先做四原例的真实双 layout 路由核验，不新写一套生产 lowering。

## P1 既有覆盖边界与 P2 有意限制

- **TM-03b**：复用 [泛型 nullable 普查](../../crates/lang-codegen/src/ssa/unit_lower/compatibility_census/generic_nullable_container.rs) 的 Int strict baseline 以及 `native/unit_generic_container_tests.rs::unit_generic_body_native_nullable_resource_and_empty_container` 的资源原生基础。只对同一合法 nullable、body/container 形态补 Copyable/MoveOnly/资源对照，不扩展全部泛型或 nullable 准入。
- **TM-04**：已有深层 String leaf 物理证明；`refine/subset/range_borrow/this_map_binding.rs::prove_current_receiver_map_binding` 是 Map<String,String> 的局部门。复核同形类型替换、同一 root、活借用、实际投影结果类型；残余清单 BR-X04 已独立批准对应固定形态，直接复用、不重复开发，不打开计算索引、突变、逃逸与任意投影。
- **TM-05**：[SPEC-1576](../../docs/archive/specs/1576-v1-conditional-owner-drop.md) 为通用条件 owner 析构的既有基础；P0-03/P0-04 仍按各自实际 route 与物理清理验收，不把仅 compile 或观察回执当 native/SSA 完整通过。保留 P0-03 精确当轮 source 与退出借用释放、P0-04 区分可观察 deinit 邻接负例。避免重复 V1 线生产实现。
- **TM-06a**：复用 [非尾部 callback 普查](../../crates/lang-codegen/src/ssa/unit_lower/compatibility_census/non_last_borrowed_forward.rs) 的 RCB07 Int 基础，在相同实际 incoming suffix、hidden capture、交付目标及退出合同下做返回能力代表补验。RCB08 要求具体 owning closure 的 typed return 已独立跟进；两者都不属于扩大捕获、输入、逃逸或 ABI。
- **TM-06b**：[SPEC-1448](../../docs/specs/active/1448-cb-retained-map-choice.md) / [SPEC-1492](../../docs/specs/active/1492-cb-retained-map-refine.md) 的固定 Map choice 属既定窄键值及 Unit callback return，不能把该 Unit 返回当 generic 回调结果缺陷；复用 Map 借用既有回归，不自动扩展。
- **TM-07**：`drop_planner/loan_named_region.rs`、`loan_consumer_region.rs`、`loan_receiver_region.rs` 和 `call_loan_end.rs` 及 CG `refine/subset/imported_receiver_route/int_return.rs` 中的特定类型门作为静态候选。eb684 已实际定位具名 lender 的 Long/Float 同形四观察，真实 Shared loan→CallReturn End→Named Drop 完整，protocol3 Unsupported、named receipt 0，合法普通 C。后继仅此已证缺口优先；其余先用单一能力替换、固定实际 lender/callee/caller 及 spans，证明同一 typed/loan 身份、结束/清理顺序与普通路由；保留错误来源和活借用负控。不得仅凭 receipt-only 结果声称默认入口支持，不打开本属非法的逃逸/返回来源。
- **TM-08**：[ADR-0049](../../docs/adr/accepted/0049-scoped-owned-int-snapshot-relay.md) / [SPEC-1043](../../docs/specs/active/1043-scoped-owned-int-snapshot-relay.md) 的 Int Copy snapshot 一跳交付及 [RCB05 具体身份](../../docs/proposals/rcb05-concrete-owned-identity.md) 是有意限定的合同；与 TM-06b 一样，仅做有限覆盖对账。更宽 ABI 或类型变体需要独立合同，不是本专项自动缺口。


## 2027-01-01 同类能力统一核销矩阵

本轮静态核对固定候选 `1705813100cbd69306a9cfff88b3dbc4c7782f88`（tree `54304d7e9a11ff3ac8ccd728a09c5f6bd7e7e0d2`），不是 main 验收。历史实际回执保留原身份；#1032 已合入 `811f490f`，本轮仅对账实际同项（TM-01 见 CL01，其余新本地成果不是 main 交付）；本轮不执行构建。下表 **A**=已有固定身份实际回执（明确原始或本地待合批），**S**=已有测试或静态边界，**P**=同合同合法补验，**D**=明确规范限制或独立设计。S/P 不代表失效或通过。TM-03b 已完成的本地有界验收（详见当前增量）不另立任务。三类能力分别记 Copyable（Int、Long、Float；其他实际类型按需补）、MoveOnly 无可观察 deinit（String）、MoveOnly 有可观察 deinit（Resource）；不把类型替换误当语义扩张，也不铺开笛卡尔积。矩阵行是本表既有工作调度细分，不产生新 Spec。

### 闭包及回调：捕获 C 与参数/返回 R 分开

| ID / 优先级 | 合同维度 | 现状、具体锚点与有限剩余 |
| --- | --- | --- |
| CL01 / P0 已合入窄合同 | 无捕获 owning callback R | A：TM-01 旧失败由本地 7d5 CG、42f CLI 严格回执补齐，且该实现及 exact 测试已随 #1032 合入 `811f490f`（前述回执不冒充 main 实跑），Int/Long/Float/String/fresh Resource 的直接及一跳，不扩捕获/存储；复用 [thin_owned_move_callback](../../crates/lang-cli/tests/project_cli/v1_refine_acceptance/thin_owned_move_callback.rs) 的 `thin_owned_callback_return_families_keep_direct_and_one_hop_owned_results`；不再开发。 |
| CL02 / P0 已实施待交付 | immutable callable field：捕获 C、返回 R、holder 清理独立 | A：RCB08 c52 CG、42f CLI，单一 readonly owned capture，Int/Long/Float、fresh/clone String、fresh Resource；重复调用、每个结果独立，holder deinit 独立。见 [rcb08_direct_field](../../crates/lang-cli/tests/native_cli/rcb08_direct_field.rs)；不等于任意 holder/capture 组合通过。 |
| CL03 / P1 | local writer / 借用与 mutating 捕获 C | A：e6aa wrapper 狭义 Int writer Unit，单次/两次双入口；S：[mutating_closure_non_scalar](../../crates/lang-cli/tests/native_cli/mutating_closure_non_scalar.rs)、[bound_mutating_closures](../../crates/lang-cli/tests/native_cli/bound_mutating_closures.rs)、[generic_mutating_callback](../../crates/lang-cli/tests/native_cli/generic_mutating_callback.rs) 已有 Double/String/Resource、泛型及 forwarded capture 源测试；先取实际回执。A：eb684 本地新增 Float32 同形具名 writer 重复两次更新，双 native 入口实际 `6.0\n`、exit0、stderr 空；未观测严格 Refine。P：只对其他合法同形缺证（如 Long）或 String/Resource 实际缺口补验，固定 RootPlace，不假定返回类型也已验证。 |
| CL04 / P1 | non-last borrowed forward R（TM-06a） | A：RCB07 667e/9ca 仅 Int、固定 List<Int> 后缀与实际 hidden capture；[non_last_borrowed_forward](../../crates/lang-codegen/src/ssa/unit_lower/compatibility_census/non_last_borrowed_forward.rs)；S：`scoped_borrowed/non_last_forward.rs` 当前窄结果 gate 为 Int/Long/Float，Borrow Int 输入、Int 捕获和 List<Int> 后缀仍固定。A：历史 Long/Float 双布局仅 PlannedThunk，实际 non-last-signature=false；本地 d278 Long/Float 四严格、原 Int、改名及混合类型负控 7/7，原生两类双入口精确通过。固定 List<Int> 后缀、Borrow Int 输入、Int hidden capture、同一数值结果 τ 及实际 worker/hop/thunk，待正式交付；String/Resource 仍需独立合同，不扩大 ABI。 |
| CL05 / P1 | 参数、返回及存储/逃逸形态 | A：既有 RCB02/03/04/06/14 的有界词法捕获、同步重借用、returned/stored callback；复用 [D10 R07 回执](../../docs/architecture/unit-retirement-d10-r07-evidence.md)。S：[closure_delivery](../../crates/lang-cli/tests/native_cli/closure_delivery.rs) 的局部尾部 move、nullable 参数、method closure、直接调用返回闭包；[returned_closure_drop](../../crates/lang-cli/tests/native_cli/returned_closure_drop.rs) 的资源活至 scope/drop。P：仅具体闭包交付形态已准入但缺同一参数或结果类别证据时补一次，捕获后值的所有权、结果独立及 caller cleanup 分开断言。RCB09–12 更宽存储布局/多路返回仍须独立合同。 |
| CL06 / P2 | 固定身份与禁止项 | D：RCB05 明定 move()->Int、ADR0049 copy snapshot、TM-06b 固定 Unit Map choice；[accepted_source_lowering](../../crates/lang-cli/tests/native_cli/accepted_source_lowering.rs)::`storing_a_function_value_is_reported_at_the_construction` 对通用容器/类/enum callable 表示的 L0145 是原边界，不能用 erased ABI 绕过。借用或 mutating closure 不可逃逸，owned 捕获只在闭包 drop 释放、不可反复 invocation 移出捕获本身；fresh/clone String 或 fresh Resource 可以独立返回。普通 move capture 默认只读，不打开 inout、线程移交、未知布局；Transferable 不是 Copyable 同义。 |

### 循环：携带值、provider、元素及退出边

| ID / 优先级 | 合同维度 | 现状、具体锚点与有限剩余 |
| --- | --- | --- |
| L01 / P1 | while 携带 Copyable 值 | S：[scalar](../../crates/lang-codegen/src/ssa/refine_subset_tests/scalar.rs)::`scalar_calls_control_and_generic_execute_through_the_native_entry` 的 Int sum_to，[loop_replay](../../crates/lang-codegen/src/ssa/unit_lower/compatibility_census/loop_replay.rs)。A：Long accumulator while/loop 双布局四次严格 Refine；Float 历史四次 Compatibility，但 d278 的四次严格 Refine、改名、邻接及一个 Long 对照 7/7、Float while/loop 双入口原生通过。A：a47f9e46 补验 c27 每轮 Float32 rounding 对照严格双布局及原生双入口均通过；只补该原数值合同，不扩 Float/Double 全部组合。String/Resource 携带属于真实 owner 生命周期，转 E2 LP/CF/P0-03，不按标量替换。 |
| L02 / P1 | 具名/临时 Array、List、MutableList 的 Borrow element | A：TM-03 旧双入口 native 8/8，本地 c52 严格8及邻接2；S：[provider_loop_edges](../../crates/lang-codegen/src/ssa/refine_subset_tests/temporary_sequential_for/provider_loop_edges.rs) 的 array break/exhaust、String continue、factory continue。P：同形缺失的 named/temporary List 或 MutableList 一次代表性替换 Int/Long/Float、String、Resource；Continue 只结束元素借用，其他退出先 EndElement/FinishProvider/EndSource，临时 source 唯一 Drop，传入 provider 不误 drop。 |
| L03 / P1 | Map key 固定合法、value 三类 | S：[nullable_map_values](../../crates/lang-cli/tests/native_cli/nullable_map_values.rs) 的 string tuple presence 内层 while break/continue、Float payload occupancy，[integer_map_keys](../../crates/lang-cli/tests/native_cli/integer_map_keys.rs)。P：固定可 Hashable Int 或 String key，补同一 Map 迭代 value 的缺失代表，插入顺序及 Borrow key/value；Resource 在容器清理而非循环元素 move。 |
| L04 / P1 | nullable / when / join provider | S：[loop_binding_narrowing](../../crates/lang-cli/tests/native_cli/loop_binding_narrowing.rs) 的 nullable scalar、owned nullable、early exit、enum/Result；[while_flow_tests](../../crates/lang-codegen/src/ssa/while_flow_tests.rs)。P：同一已准入具体来源及合法选路，补未证活跃 tag/owner 对应结束次序；多代跨源、多 root 和复杂合流复用 E2 有界合同，不扩任意来源。 |
| L05 / P2 对账 | integer Range、View | S：[integer_range](../../crates/lang-cli/tests/native_cli/integer_range.rs) 的 Long 和 empty range 测试，已有 E2/E3 Range 实际切片。D：Range 是整数 contract，不能改成 Float/String/Resource；View 为非拥有借用，不搬走元素或把尚无 Map 支持当回归。同形合法 View payload 缺证才作 P1 小探针。 |

### 容器：元素能力与容器 owner 分离

| ID / 优先级 | 合同维度 | 现状、具体锚点与有限剩余 |
| --- | --- | --- |
| TM-C01 / P1 | own 交付及泛型 inout | S：[unit_generic_container_tests](../../crates/lang-codegen/src/native/unit_generic_container_tests.rs) 的 scalar/string、resource relay 逆序 drop，[generic_inout_list](../../crates/lang-codegen/src/ssa/unit_lower/compatibility_census/generic_inout_list.rs)、[mutable_list_delivery](../../crates/lang-cli/tests/native_cli/mutable_list_delivery.rs)。P：复用同形 direct/relay 或 generic inout，补缺失三类元素而不改变容器 owned/borrow ABI；TM03b 已排队不重复。 |
| TM-C02 / P1 | read / Borrow / Copy | S：[element_place_internal_errors](../../crates/lang-cli/tests/native_cli/element_place_internal_errors.rs) 的 resource element index 保留容器、copyable assertion、field value copy-or-reject。P：保持同一 provider，Copyable 读值 vs String/Resource 借用，实际 loan end；禁止隐式 move 出 Borrow 元素；显式 clone/remove 各自合同。 |
| TM-C03 / P1 | replace/swap/remove | S：[inout_array_replace](../../crates/lang-cli/tests/project_cli/inout_array_replace.rs) old result/early RHS return，[element_place_internal_errors](../../crates/lang-cli/tests/native_cli/element_place_internal_errors.rs) index-before-value 和 swap，[non_empty_map_of_native](../../crates/lang-cli/tests/native_cli/non_empty_map_of_native.rs) put/remove。P：合法同形补 String/Resource 旧 owner 返回/清理及 Long/Float 值；正常 commit 与 RHS 提前退出分别断言，保留 bounds/alias/所有权负控。 |
| TM-C04 / P1 | Map value access、field、MBC | S：[generic_map_params](../../crates/lang-cli/tests/native_cli/generic_map_params.rs)、[nullable_map_values](../../crates/lang-cli/tests/native_cli/nullable_map_values.rs)、[v1_leveldb_this_map](../../crates/lang-codegen/src/ssa/unit_lower/compatibility_census/v1_leveldb_this_map.rs)，MBC 本地 #1032 现有切片复用；`this_map_binding.rs::prove_current_receiver_map_binding` 固定 String/String 是静态门而非全局拒绝。P：固定 String 或 Int 合法键，只切换 V；Copyable get vs MoveOnly requireValue/withValue 借用，nullable get 不擅自 flatten。D：Hashable 独立，Float/Double 及普通未 Hashable 类不能当 Map key。 |
| TM-C05 / P0 | nullable V 的 owning remove | S：Guide12 Map 修改合同 `remove(K): V?` 对 nullable V flatten；[SPEC0288](../../docs/archive/specs/0288-map-native-execution.md) §2.11–2.13、[SPEC0294](../../docs/archive/specs/0294-map-put-control-exit.md) 历史明确未支持；[lower_frontend_map_tests](../../crates/lang-codegen/src/ssa/lower_frontend_map_tests.rs) 与 [mutable_list_delivery_tests](../../crates/lang-codegen/src/ssa/mutable_list_delivery_tests.rs) 原预期 UnsupportedNode 测试已改为窄正向物理回归，保留 wider/source 边界。A：历史固定 Int key、Resource? 双入口 build UnsupportedNode；d278 两 CG 正向、wider 和同槽 verifier 4/5、两原生 selector 双入口实际成功（普通 local owned / direct inout formal root）。A：a47f9e46 实测 2777991 修正后的完整捕获负控通过（field、capture L0135、persistent-slot）；当前窄正向及负控已完成本地验收，待正式交付。Int?/String? 不自动支持，不改变 nullable get/[] 或新增三态 API。 |
| TM-C06 / P1 | nested projection、field / element | A：BR-X04、VPL01 本地狭义接入随 #1032 待交付；[brx04_ordinary](../../crates/lang-codegen/src/ssa/unit_lower/compatibility_census/brx04_ordinary.rs) 同源实际计划、Refine、bounds。S：[element_place_internal_errors](../../crates/lang-cli/tests/native_cli/element_place_internal_errors.rs) named/temporary root 负控。P：仅合法同形叶能力缺证；D：临时容器写入、任意计算投影、共享借用移出及活借用突变不打开。 |

### 横向能力：独立缺口，按优先级去重

| ID / 优先级 | 合同维度 | 现状、具体锚点与剩余 |
| --- | --- | --- |
| TM-X01 / P0 | generic own T 条件选值 | A：精确泛型 `pick(flag, own a, own b)` 的 expression/explicit，Int/Long/Resource 全过，Float/String explicit 全过，Float/String expression 两布局 FE0、build MissingFact、无原生结果。诊断确认实际 Refine family gate 拒绝后走 Compatibility；模板 T 正确的互补 custody/条件 Drop 事实已存在。A：d278 Float 等价 expression 两严格布局与双入口原生实际通过，具体 Copyable 无 Drop；String expression 仍为旧 MissingFact 诊断（harness PASS 非能力通过）。A：a47f9e46 String 第二阶段实际严格双布局 pick R、main C，选中 owner 转 caller、未选 owner 唯一清理、caller 独立清理，expression/explicit 双入口原生通过。A：278 后继原样及改名 String expression 双布局 pick/main R，实际原样双入口 native 通过；explicit 两者 C，反向 worker 在 abf9 两单独实测诊断为 MissingFact（SSA 之前，非 C/C 成功）。A：cb9062a1 本地反向 String worker/caller 双布局实际 R/R、严格 SSA/LLVM 与 b→a 正式参数清理顺序、反向物理选值及 caller 独立清理，双入口原生精确输出通过；反向 Float 两布局实际 R/R（worker 的 Float32 选值与无 Drop 严格，caller 仅路由观察，不扩合同）。P：D10 尚有 explicit 路由消费者，对照 C 不是原生失败；反向窄缺口已实测，待交付，按 [D10 真实消费者清单](../../docs/architecture/unit-retirement-d10-checklist.md) 继续核查；保留 [ownership_elvis_fallback_move](../../crates/lang-frontend/tests/ownership_elvis_fallback_move.rs) 一臂 Borrow 拒绝及已验证 L0131，不扩泛型 ABI。 |
| TM-X02 / P1 | R02b 标量 class factory | A：R02 原 Int 单字段 companion factory 的严格本地已有回执；[companion_factory](../../crates/lang-codegen/src/ssa/unit_lower/compatibility_census/companion_factory.rs)。P：保持具体 class、单一字段、同名义调用及 owned return，替换 Long，不扩通用工厂。 |
| TM-X03 / P1 | non-source inout 辅助参数 + Borrow return | S：[borrow_result_boundary_tests](../../crates/lang-codegen/src/ssa/borrow_result_boundary_tests.rs) 的 single/unit lowering unsupported；[mixed_borrow_boundary_tests](../../crates/lang-codegen/src/ssa/mixed_borrow_boundary_tests.rs) 与 [exclusive_auxiliary](../../crates/lang-frontend/tests/unit_direct_call_loan_ends/exclusive_auxiliary.rs) 独立来源。P：实际到达调用、source 与 other 分根，aux loan 在 CallReturn End、结果仍活；只补非来源 inout 普通路径，与 X09 分开。 |
| TM-X04 / P1 | static generic interface R→R | S：[unit_interface_delegation_tests](../../crates/lang-codegen/src/native/unit_interface_delegation_tests.rs)::`generic_interface_owner_and_callable_delegation_links_and_runs` Long。P：保持 concrete static dispatch，替换 String/Resource 同一 own R 进/出、资源 caller 唯一 cleanup；不扩 dynamic interface。 |
| TM-X05 / P1 | generic inout 一跳 | S：[generic_scalar_inout](../../crates/lang-cli/tests/native_cli/generic_scalar_inout.rs) 直接 Int/Bool/NullableInt/Resource，一跳 Int。A：String/Resource 一跳现有同合同双入口原生通过（具体回执见当前增量）；写回及旧值 drop 测例已完成，不重复开发，禁止从 inout move-out。 |
| TM-X06 / P1 | tagged aggregate Result/enum/Nullable | S：[result_generic_propagation](../../crates/lang-cli/tests/native_cli/result_generic_propagation.rs)、[result_payload_composition](../../crates/lang-cli/tests/native_cli/result_payload_composition.rs)、[generic_enum_case_value](../../crates/lang-cli/tests/native_cli/generic_enum_case_value.rs)、[nullable_owner_delivery](../../crates/lang-cli/tests/native_cli/nullable_owner_delivery.rs)；复用 TM02/03b，不重跑。P：仅缺实际 active payload、同一 tag、具名物理 cleanup 的类别探针，不泛化 layout 统一。 |
| TM-X07 / P1 | nested RHS 提前退出 | S：[element_place_internal_errors](../../crates/lang-cli/tests/native_cli/element_place_internal_errors.rs)、[nested_field_assignment](../../crates/lang-cli/tests/native_cli/nested_field_assignment.rs)、[inout_array_replace](../../crates/lang-cli/tests/project_cli/inout_array_replace.rs)。P：同一 RHS return/? 与正常 write pair，旧值唯一 owner、未提交不写回、退出时 pending owner 清理；与 TM-C03 共用 probe，不再建矩阵。 |
| TM-X08 / P2 | generic nominal own deinit | D：[generic_resource_class](../../crates/lang-cli/tests/native_cli/generic_resource_class.rs)::`generic_class_with_own_deinit_stays_rejected` 明确当前边界；generic holder 含资源字段不等于 generic own deinit。独立 instance 析构设计，不自动开放。 |
| TM-X09 / P2 | inout source borrowed result | D：Guide10 允许 shared reborrow，但当前普通生产实现延迟；[mixed_borrow_boundary_tests](../../crates/lang-codegen/src/ssa/mixed_borrow_boundary_tests.rs)、[exclusive_auxiliary](../../crates/lang-frontend/tests/unit_direct_call_loan_ends/exclusive_auxiliary.rs) 有明确 deferred 边界；不是语言永久禁令。先设计 parent suspension、result/child End 后 resume，不允许 exclusive result，不能由 X03 自动放开。 |

**有限收尾顺序**：P0 X01 String 窄 worker/caller 原样及反向的实际原生验收已完成（反向 cb9062a1 本地待交付）；原 abf9 MissingFact 为历史恢复标记，explicit C 的实际 D10 路由消费者另行核查；C05 当前 Resource? 窄正向及修正负控均已通过。P1 CL04、L01 bounded（含 Float32 rounding）已实际通过，待正式交付；其余 P1 先消化已有证据，先处理 TM-07 已定位具名 Long/Float 凭据缺口（consumer/receiver lender、String/Resource fresh caller owner 仍独立同合同补验，见上节静态锚点）和上述具体余项按来源相同的小组推进。闭包所有权、循环、容器各自的非法负控与 P2 设计边界不得改作正例。仅真实首拒或合法已证缺项才拆开发任务；不得将已成功普通 lowering 的严格路由失败报为原生编译器错误。

## 2027-01-01 当前串行验收增量（仅实际切片）

- **原队列与补验**：`1705813` / `54304d7` 原串行 FE 4/4、CG 15/18；`acf3fbf` / `3a7828e` 已恢复串行验收。合计原队列不同 selector 29/31（不是对 acf3 全量重跑），R05 helper、R06 Project、P003 私有 guard / 公开 compile-only host、inout method propagation 实际补验成功；P003 不执行 poll 原生或宣称完整生产事务交付。剩余两个是 TM-03b String 严格路由；历史原身份保留。D10 具体核销仍以主清册为准。
- **TM-03b**：Int 为原 baseline；`1705813` 上 Long/Float/Resource 在 Array/List/MutableList × memory/project 18 次严格 Refine，String Array 两次曾 caller C/worker R；后续独立 `ae9bfbc` / `3aabd18` String 三种容器 × 两布局六次 caller/worker R、SSA/LLVM / 实际 normal-path cleanup 严格通过，原生 String nullable Array 双入口通过，邻接负控、Long memory 对照成功；纯改名测试一度失败，`f2c0b6c` / `92b3fcf` 修正后两布局严格实际通过。只核销该固定有限矩阵，不称任意泛型、容器全面通过或已合入。
- **P0 TM-C05 / TM-X01**：`e9690ae` / `858e979` 的 nullable Map owned Resource remove 双入口 FE0、build UnsupportedNode（Single 2/Project 1），未运行 native。泛型 pick 10 个程序中 8 个双入口 check/build/native 成功（Int/Long/Resource expression 与 explicit，Float/String explicit）；Float/String expression 的两入口 FE0、build InvalidModel MissingFact，无原生；原 L0131 负控实际通过。Resource 输出验证未选值释放一次、被选值转调用方独立释放。不能据此核销 Int?/String? Map remove 或 generic 所有形态。
- **P1 CL04/L01/TM-X05**：`c81575c` / `fc46da0` Long while/裸 loop 四次严格 Refine 通过；Float 四次实际严格验收失败（后续 `f2c0b6c` 明确为 Compatibility，普通 lowering 成功）。TM06a Long/Float 双布局四个严格探针失败，原 Int 严格测试通过；实际普通 SSA/LLVM 成功但仅 PlannedThunk，不是已认证 DirectBorrowedWorker。TM-X05 String / Resource 一跳泛型 inout 两个正例均真实双入口 native 通过，保留现行 inout 约束。未在这份日志执行 TM06a/L01 native。
- **f2c0 诊断**：15 个 selector 中 7 个 harness 实际成功（TM-03b 纯改名、TM-X01 四个预期的编译失败诊断和两个显式返回成功对照），8 个严格路由/凭据测试失败（Float loop 四、TM06a 四）。[原始泛型条件诊断](../../crates/lang-codegen/src/ssa/unit_lower/compatibility_census/canonical_std_graph/p0_conditional_ordinary/tm_x01_conditional_generic.rs) 真正记录普通 FE diagnostic=[]、ResourceLifetime e3 defer 后封闭条件所有权产品，a/b 两边互补 Moved/Held、ControlTransfer 条件 Drop 前端事实已认证（不是完整产物事务证明）；实际 Refine gate 为 signature/body/loop/temporary/drops=true、family=false，随后 Compatibility 首次 MissingFact 源码整个 `if (flag) a else b`（single 53..71/project 65..83），SSA/LLVM/native 均未到达。两个 explicit 控制在诊断已验证 SSA/LLVM，Float pick C/main R、String 两者 C；本次未运行 native，不把 harness PASS 算作四个编译能力通过。TM06a 诊断实际 non-last-signature=false、custody 未发布；证据不支持放宽全局 family 规则。
- **#1032 单独身份（10:15 SGT 历史快照；后继已合入）**：`37c` 的 F5/F6 为历史通过；当时远端 #1032 已推送 `8eb22c48bc9e2dc3e3c8b8a0ac184548d1f58aa0`、OPEN 未合入，新 SHA F5/F6 实际通过；截至 10:15 SGT Code CI 同一 retry run 53069044876 15 success/2 in-progress/1 skipped，未完成，不能当全绿。独立 `ddf6433` / `9748935` 原教程 raw 132B SHA-256 `6c9eecdafb9cb1c02ba9f1a84915a303205408441dc4372c9770bdd4e68c534c` 的 [捕获写闭包](../../crates/lang-cli/tests/native_cli/bound_mutating_closures.rs) 测试已实际双 native 入口退出0、stdout 精确 `1\n2\n` / stderr 空；`8eb22c48` 同一测试只移除 ignore，匹配的教程/manifest 仅窄行退役（当时已推送、未合入），不能视为一般嵌套 / 逃逸 / 其他类型 writer 支持。后继同 head `8eb22c48` Code CI/F5/F6 实际成功，#1032 正常合入 official main `811f490f`（tree `5dbcb523` 与该 head 完全一致）；独立 main Code CI 尚未据此核销。非上述候选的实际结果不可移记到远端 main。

- **d278 29-selector 定向实际结果（2027-01-01 10:18 SGT）**：精确 `d2781794d5cbbb3cdcc680e64b31cf2972816e01` / tree `04386f30bb52818341f792f4807d56bd2fa4b433`，28/29 PASS（CG22/23、native6/6）；编译产物在同一次实际串行任务中重建，非 main CI。以下仅按批准的窄合同登记，不回填旧回执或重复已通过的分母。
  - TM-06a Long/Float 双布局四正、原 Int、改名、mixed-result 负控 7/7：实际 Refine worker/hop/thunk，源后缀及 hidden capture 同一 loan/cleanup 身份、独立物理结果与 mutation 证明；native Long/Float 双入口通过。L01 Float while/bare loop 四严格、改名、邻接与受影响 Long 对照 7/7；native while/bare 两 selector 双入口通过，实际 Float32 与 Int32 control 分开，已有 exact values 不能独立证明跨轮 rounding；c27de250 test-only precision donor 静审通过、尚未执行。
  - TM-X01 Float expression 双布局 strict pick/main R、SSA/LLVM 及实际分支极性、Copyable 物理值/无 owner Drop 2/2；Float explicit 控制通过（pick C/main R）。Float expression 原生双入口 exit0/stdout `left\nright\n`、stderr 空。String expression 旧诊断控制通过，仅证实 MissingFact 如预期，不是 String 支持；用户已批准后续同合同 String 第二阶段，尚未实际。不得将 String 的模板事实或旧 explicit 成功迁记为 expression 成功。
  - TM-C05 canonical `MutableMap<Int,R?>`、实际普通 local/formal root、Resource? flatten：两个严格正向、wider 邻接拒绝与 verifier 同槽鉴定 4/5；两个 native selector 双入口成功，原例精确输出 `none\nmissing 2\nnone\nnull-slot 1\nvalue 7\ndrop 7\nfound 0\n`，另有 owned-root residue 正控。唯一失败是 `flattened_nullable_remove_rejects_field_and_captured_roots` 测试预期而非该窄正向：第一 field 例已到达预期拒绝，第二 capture `m.remove(1)` 在真实 FE 报 L0135（receiver m span109..110，第三 persistent-slot 例未运行）；这是当前 Guide07 的借用/捕获边界，不能将其视为合法正向。独立 `2777991aec5e8c41328f52f27b713319bcc47108` test-only 修正已静审（精确 L0135、原 source/range，未改变 field/persistent-slot guards），未实测；待补验这一 selector 后才闭合当前负控。不给 Int?/String?/field/captured/persistent/generic wider route 新准入。

- **a47 12-selector 后续定向实际结果（2027-01-01 10:34 SGT）**：精确 `a47f9e46b40808c0f1270de9106ffb22b1273c6a` / tree `77747ab5f217921ff723a28813ea87d2551034ef`，12/12 PASS（CG8/8、native4/4），同一串行任务重建产物，非 main CI。此为独立增量，不回改 d278 的历史 28/29。
  - TM-C05 修正后完整 field/capture/persistent-slot 负控 1/1 通过；保留 L0135 实际 FE 拒绝及其余拒绝边界，不是新增 Map 准入。
  - L01 rounding 1 个严格 selector 双布局、1 个原生 selector 双入口均通过，验证 Float32 每轮舍入及提前返回；不推及其他类型或更宽循环形态。
  - TM-X01 String expression 双布局 strict pick R/main C，SSA/LLVM、互斥选值与未选 owner 唯一清理、caller 每次独立返回 owner 清理及错误同槽复用拒绝的物理检查均通过。String expression 与 explicit 双入口 FE/build/native exit0、stdout 精确 `left\nright\n`、stderr 空；错误复用原负控双入口仍 L0131。受影响 Float expression 双布局 pick/main R 实际复验通过；explicit 控制仍为 Float pick C/main R、String pick/main C（单布局控制），不宣称 D10 路由全部 R，String caller/explicit 的真实 C 消费者须另行核查。上述窄验收待正式交付，不是改 Guide 或扩大泛型 ABI。

- **后继 R08 分树实测**：精确 `27846e3bef092511f21a14a865eebb83cd6b9b40` / tree `6d9b0e6bbf073392e206c4a89aeeedb64e7290cb` 的 12 selector，10/12 PASS；原样及改名 String expression 双布局四 CG，pick/main 均 Refine、真实 caller physical tape、显式 String 双 C 对照、Float 三控制、String expression native 双入口通过。失败的两个反向 worker 控制未到达 SSA。后继 `abf9c33dd10a9ff7d4858b530837a5ecb58421ca` / tree `16a09234b888e76ba6aa1de13837b6db544dec8e` 的两个独立 selector 分别实际 PASS：验证同一合法反向 worker 在 ordinary lowering 首次 MissingFact、SSA/LLVM/native 未到达，不代表其已支持，也不改原 278 的历史失败分母。
- **cb9062a1 反向窄修复实际验收（2027-01-01 13:52 SGT，本地分树待交付）**：固定 `cb9062a1b595738f64e90403046d517046482851` / tree `2911c4b94023fd6e8f1febea4de46547bfe63f0a`，CG 7/7、native 1/1，合计 8/8 selector（不含构建步骤）。反向 String `if (flag) b else a` 的原样 caller 与 worker 在 Single-like/Project-like 两布局严格 R/R，真实 source-qualified branch0=(a Held, b Moved)、branch1=(a Moved, b Held)、正式参数逆序 b→a 清理，物理选中 owner 返回、未选 owner 槽唯一清理、原 24-op caller 真实两次 transfer/loan/End/Drop 及同类型错值/错误边负控，独立 SSA/LLVM 实际通过。反向 Float 两布局实际路由 pick/main 均 R；严格 oracle 仅核 worker 的选中 Float32 原参数、具体 Copyable 无 owner Drop 和实际 SSA/LLVM；不宣称新增 Float caller 准入或 native。原 String ordinary Single 与改名 Project 正例仍 R/R；显式 String Project 邻控仍 C/C 且 SSA/LLVM 成功。反向 String 原生 selector `conditional_owner_drop::generic_return_census::reversed_expression_string` 实际 Single/Project FE/build/native 均退出0，stdout 分别精确 `discard-right\ndiscard-left\n`，stderr 空。旧 278/abf9 MissingFact 及失败分母保留；本轮只修复现有同源、两正式参数排列各选不同 root 的窄门，不扩大 explicit、ABI 或全局 Compatibility 退役。

- **eb684 5-selector 定向实际结果（2027-01-01 12:46 SGT）**：固定 `eb684b20a7ac0d34cd820c2d0734ccb615913084` / tree `3b0bbfed8394156fee6018342b28a07644dd52ad`，基于 official `89e1a41450f4b8f1930df0631617004b4b1e56ea`；5/5 harness PASS（CG4/4、native1/1），非 main CI，也不等于 5 个严格 Refine 正例。TM07 `tm07_named_numeric` 的 Long/Float × memory/rooted：真实 FE 无诊断，Shared 根 `SymbolId(3)`、实际 Direct CallReturn End 后同一 Named Drop；caller/callee 均 Compatibility、protocol3=[Unsupported]、实际 named receipts=0，SSA/LLVM 校验通过；没有 native、Refine 或 Complete3 证据，确认窄具名凭据和路由缺口而非普通编译失败。CL03 `bound_float_writer_updates_its_root_both_entries` 原 Double 同形，Float32 双入口真实输出 `6.0\n`、exit0/stderr 空，无严格路由观测；两批次分别待交付，不推定其他闭包或借用组合。

固定实际回执（identity.json / results.json SHA-256；回执目录标识用于复查，不是测试或生产输入）：

- `e23-next4-main506cf-1705813-actual-20270101-083608`：`9e30f690d7b0a3c34d608eab474af5467ee72c3bf4e63d5136ae6d658fdf381d` / `d2fd44cd486066102c01ea4a3561c0a34f2779924532d80f38f8d633d42c0078`。
- `e23-next4-acf3fbf-resume-actual-20270101-085909`：`5c79ca02542e0ec4bbb49241e2c999267625c71ba493bf46bb51629daacb153e` / `c5556fc310b390d50f64e767536ca9651a2e87d85fb38bd5eaa01fdacd3c558c`。
- `e23-type-family-e9690ae-mtime-resume-actual-20270101-090644`：`d54fdc19a9759fafe49a3ae8429b1ba7b7b62ed93afe4d7287b1fba8c4e70b84` / `058e2924496e7290ffe326204b7647642aaaa58fe1797b6cce81f87dfe9f9b90`。
- `e23-type-family-p1-c81575c-actual-20270101-090939`：`982d0614e529ef506f4087c3300ccdd0542cb3541b4cb717c1fce1d78d1815d7` / `4ff4fc30fa668fa39360b84d25aa41af0dff7782c1839db51e9a85b7ddbdfa0b`。
- `e23-tm03b-string-ae9bfbc-actual-20270101-091533`：`df433b942b4be6a0e93e08061469267f34a8b6a6d3e47dc90b0c2d7f2599bfb3` / `d51110edc4ad3db644821bb0271924d0186962eaa9a234c6ac7fd9028311e4b5`。
- `e23-diagnostic-f2c0b6c-actual-20270101-092024`：`e4a53b87328bc277857ca32c6bfcc79615fc1b5a4f2ec0bff23314230d319816` / `2c2002f207d56828d055ec08e3258b9c6076c71b73ac2323b237a507a18ee78a`。
- `e23-1032-ddf6433-raw-closure-actual-20270101-091349`：`1391fd449b97ab29d1c5f3e742dba10d1fb250a8ed3f141e1668ed22abe416c9` / `e305a2ed3b42f8c6f4b4638ac3dbbc03204aa485d556e7699f36f27d9e32b28d`。
- `e23-type-stage-d278179-actual-20270101-101312`：identity `1121c344c556be3a79a94b24e060809b1d9ab4ea8bbe4c51d52a4ea479fdd5d7` / results `9dcf83386d217b110bcca74b7c587d3515e392e9f85d1473e7556356a310c53f`；CG artifact `2a6fb085aedc859f3dfea33ec7f45de8ea22d67eb970095b2e59e0be88ba8554`，native-test artifact `b4481b1cc9eaec572c41fc4fefa874bdaca9bde951a2d5007178d4704811f890`，kovenc `947eb71eecffb228e797b3cccd137ced587162f965a1723993218067a143561a`。

- `e23-type-string-precision-a47f9e4-actual-20270101-103058`：identity `ea8fd22c8fed4970554743943459cb18a645a3457c1655a0a4102f1fbf02b011` / results `b55a1041c59c41c65ca0a9dc4e85780c8d6c6fc4ebb163864b46173e31d38bfe`；CG artifact `87a61a135d0c85170e79447663c6764a66b62275bc597603caf5d316575b3a2e`，native-test artifact `e964796e7425ac0d1322ca10e3a76d71108cb5b6217fb862048596983035d202`，kovenc `09e7cee0fa72c5f11f10c75aa13e75a4cf2a48291df614c9ad999120b6c0b5e5`。

- `e23-d10-r08-27846e3-actual-20270101-105908`：identity `c72be3cc433276ef430d29563db768d35277687ad31524cd0e33eb00cf97a425` / results `48090d62d9513d4d29c2a0bda9f389042be49c779f20bef0c76396f9578c821a`。
- `e23-d10-r08-abf9c33-recovered-actual-20270101-111429`：identity `a50e240c1c7ce30b5d8bb79966d9dc63389661283da0c35fd918dd598ec38240` / results `227cb157dc894bce44584686dcd3dfa304e18c7c2eaf4360b99eb799b0ef2cd0`；`e23-d10-r08-abf9c33-project-resume-actual-20270101-121322`：identity `7ab54510e05b552d08a9d9b2b5e7a1337a16a166859d3340e2211f44cd80884f` / results `a181a3095677b1be6b022da8da95f162971d4f5dda950ea94a1f3054ce8651d9`。
- `e23-next-probes-eb684b2-actual-20270101-124635`：identity `d96ab4fa2945a36064083c36bf16e1e09e0ad20d36fd05d6d33db18358ae66f9` / results `e7875c0d6d05d215a041b4b67b2b096e6dbd40960eaca75de63633732438f661`；CG artifact `9a3ac5e09d0a69a94fb3ae261df5ab2d38809a1cc109c240756126c64d74adf0`，native-test artifact `b0431a97b9d44a312afc6532d995d9b731fb3d2b7df66b79bb1a38781499f760`。

- `e23-r08-reversed-cb9062a-actual-20270101-135202`：identity `f9522e7387c0d6e0ae7d1ef5f34d0a0600827665857a1d6ad11dd61df2de990c` / results `73b8ea50472939231b49309c368e045b22dedffa26c68cbf46f90e9afe6bfeec`；CG artifact `7d5187ab557d5fd01cdcae1124ef12caee2752e4ddf8697a79b31c865c74f084`，native-test artifact `cc42b0cbeecaa16850ecdf2ad8e80fb21f871ecd1e9a32242f34ed40263cccfa`。

核销不得依赖一个具体类型名就宣告整个能力族通过。只有标明固定版本、实际双入口、严格 SSA/LLVM 与普通 route/必要物理清理证据的合法切片才能升级对应状态；D10 全局退役还须继续使用真实消费者清册。不因本表 native 回执归整或固定语料通过而提前删除 Compatibility。

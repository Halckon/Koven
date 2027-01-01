# E2/E3 类型能力族专项覆盖核销清单

> **性质**：非规范回归与待核销索引 · **状态**：in-progress · **读取时机**：类型能力族覆盖对账、E2/E3 分派及 D10 路由复核 · **唯一真源**：本页 TM-01–TM-08 专项条目的证据和核销状态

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
| TM-01 | P0 | noncapturing `move () -> T`，直接或一跳 own 形式参数交付 | `PASS(check)` 16/16；Int 4/4 `PASS(build/native)`；Long/String/Resource 12/12 `FAIL(build)`。用户已批准窄返回合同，实施、严格双入口与负控仍待最终验收。 |
| TM-02 | P1 | 临时拥有 Result 的 Borrow 实参 | `PASS(check/build/native)` 8/8；`STATIC_GATE` 已定位，`PROBE` 普通 Refine 路由与物理清理，不宣称生产缺口或 Compatibility。 |
| TM-03 | P1 | factory Array 借用元素及退出路径 | `PASS(check/build/native)` 8/8；`BASE` Int 的严格 route/cleanup；`PROBE` 其余三类能力在实际普通入口的退出身份。 |
| TM-03b | P1 | 泛型 nullable / container 同形能力代表 | `BASE` 已有 Int 与资源原生切片，`PROBE` 同形三类能力的严格路由。 |
| TM-04 | P1 | 深层借用投影与 Map 字段读取 | `BASE` String 路径；`STATIC_GATE` Map 键、值的特定类型谓词；只核对同形替换，BR-X04 独立工作复用。 |
| TM-05 | P1 | 条件清理与真实析构 | `BASE` SPEC-1576；P0-03/P0-04 的来源、退出及清理证明独立，补验与当前线衔接，不重复实施。 |
| TM-06a | P1 | 非尾部 borrowed callback 转发、结果能力 | `BASE` RCB07 Int 有界场景；`PROBE` 同一已准入转发证明的返回能力代表；RCB08 独立。 |
| TM-06b | P2 | retained Map choice 的固定键值及 Unit 返回 | `NARROW` 已批准的固定合同，对账而非 generic callback 扩展。 |
| TM-07 | P1 | 具名、消费者和接收者借用凭据 | `STATIC_GATE` 特定标量/Unit 谓词；`PROBE` 同一合法来源的能力替换，区分仅凭据与普通接入。 |
| TM-08 | P2 | Copy-snapshot relay、具体 owning identity 等有意限定合同 | `NARROW` 仅既定合同；不列为该专项确认缺陷、不自动扩展。 |

## 固定实际回执

### TM-01：实际构建缺口

回执标识 `e23-p0-d10-focused-78b3e4d13e7a-actual-20261231-142835`：

- identity SHA-256：`f74e2249fc2bac92299a4c28cd921a77e44146f0bf27ff966deb8888bb2e1fb7`
- results SHA-256：`c8fcbbccbd4eda5a45203178919227a654946e23a89e68c34715af3c0a6d590e`
- raw SHA-256：`1838e514f836c17b1d0eee799fe9a37445bede0cbf19dc7157ab7cdc069531e6`

原始 direct / relay 各四个程序，每个单文件及 Project 各一次。Int、Long、String、fresh Resource 均通过 check。Int 两形态各双入口 build/native 均成功，精确 stdout 为 `21\n20\n`。其余十二次构建为 UnsupportedSource / UnsupportedNode，单文件退出 2、Project 退出 1，无 ICE、无产物，不存在原生通过结果。Long/String/Resource 预期分别为 `21\n20\n`、`fresh\n20\n`、`21\n20\ndrop 21\n`；Float 本批未测。

用户 14:30 批准仅上述直接和一跳、不捕获、零参数、一个 own callable 形参的窄返回合同。已有 [CLI 回归](../../crates/lang-cli/tests/project_cli/v1_refine_acceptance/thin_owned_move_callback.rs) 复用。实际源码边界是 FE `drop_planner/pending_call/thin_owned_delivery.rs` 的类型谓词及 CG `unit_plan/callable_instances/thin_owned.rs`、`refine/thin_owned.rs` 的物理形参与体认证。以实际同一 T、真实 Invoke / DirectCall、同一返回 ValueId 及实际调用方 owner 为依据。终点一次 callable 清理且返回同一结果；转发无提前析构、准确绑定目标；返回资源在调用方恰好一次 deinit。负控包括同型值替换、错误目标、缺失/重复清理、错误 ABI 类型、捕获/非调用/多跳/逃逸。只在既定物理表示及凭据下扩展 Copyable、String 或 fresh Resource，不打开未知泛型、Unit/Nothing、存储、捕获、容器或通用 ABI。此与已有 scoped-owning ABI 不是同一项。

### TM-02 / TM-03：原生通过，严格普通路径待补

联合回执 `e23-p0-d10-focused-78b3e4d13e7a-actual-20261231-142954`：

- identity SHA-256：`518b15640f7e3fa9140e7fd41050147e77fd2576204b84b93eca9acc8133e10f`
- results SHA-256：`42ac5b6276b9ef370cf2d02b3eb7ad238b9f90efdca6b6bfbf48a08a56c35c29`
- raw SHA-256：`1ca45cab56711592ce0d65549f4d68fbedfeeffe38ed3d0a570fb876fb28439d`

共八个原始程序、各双入口，16/16 check、build、native 精确输出且 stderr 为空。其中 TM-02 四个 Result 用例和 TM-03 四个 Array 用例各 8/8，不能重复计为两组 16/16。该回执未记录严格 Refine 路由和物理 SSA 证明。

- **TM-02**：result-long、result-float 的输出 `ok\nerr\n`；result-string 输出 `ok text\nerr text\n`；result-resource 输出 `ok A\ndrop 7\nerror A\nok B\nerr B\ndrop 8\n`，覆盖 Ok 和 Err 资源载荷及两 tag。资源例打印分支字面量，不等于借用其资源字段。FE `drop_planner/call_loan_end.rs::observes_owned_result_argument_return` 和 `cleanup_receipts.rs::collect_direct_call_ends` 及 CG `refine/subset/result_temporary_borrow.rs::completed_result_temporary_borrow` 是局部静态边界。复用 [N08 普查](../../crates/lang-codegen/src/ssa/unit_lower/compatibility_census/n08_main_temporary.rs) 的普通最终入口及真实单文件、分文件来源；逐例断言 producer 的实际调用结果、RootPlace、Shared BorrowBegin、consumer 实际调用、CallReturn BorrowEnd、同一 owner 唯一 Drop，按实际载荷区分 SharedTaggedPayloadLoan / carrier 的清理。保持已有具名、计算及有副作用 producer 边界。已有 prepared 专项测试不等于本四例通过普通入口。
- **TM-03**：array-long、array-float、array-string 均验证 `make\nvalue\nmake\nvisit\nbreak\nmake\nvisit\nvisit\nexhausted\n`；array-resource 在各真实出口还有可观察析构。复用 [factory Array 普查](../../crates/lang-codegen/src/ssa/unit_lower/compatibility_census/factory_array_formal_return.rs) 的已证 Int 严格路径、provider 身份及实际退出点，保持 authored return/break/continue/exhaust。Continue 仅结束本轮活跃元素借用，保留 provider/source；其他出口若有活跃元素借用先 EndElement、再 FinishProvider、EndSource、唯一 Drop 同一 owner。自然耗尽的 false 条件来源及 CFG 单独断言，不伪造元素析构顺序或移动出 Borrow。先做四原例的真实双 layout 路由核验，不新写一套生产 lowering。

## P1 剩余覆盖与 P2 有意边界

- **TM-03b**：复用 [泛型 nullable 普查](../../crates/lang-codegen/src/ssa/unit_lower/compatibility_census/generic_nullable_container.rs) 的 Int strict baseline 以及 `native/unit_generic_container_tests.rs::unit_generic_body_native_nullable_resource_and_empty_container` 的资源原生基础。只对同一合法 nullable、body/container 形态补 Copyable/MoveOnly/资源对照，不扩展全部泛型或 nullable 准入。
- **TM-04**：已有深层 String leaf 物理证明；`refine/subset/range_borrow/this_map_binding.rs::prove_current_receiver_map_binding` 是 Map<String,String> 的局部门。复核同形类型替换、同一 root、活借用、实际投影结果类型；残余清单 BR-X04 已独立批准对应固定形态，直接复用、不重复开发，不打开计算索引、突变、逃逸与任意投影。
- **TM-05**：[SPEC-1576](../../docs/archive/specs/1576-v1-conditional-owner-drop.md) 为通用条件 owner 析构的既有基础；P0-03/P0-04 仍按各自实际 route 与物理清理验收，不把仅 compile 或观察回执当 native/SSA 完整通过。保留 P0-03 精确当轮 source 与退出借用释放、P0-04 区分可观察 deinit 邻接负例。避免重复 V1 线生产实现。
- **TM-06a**：复用 [非尾部 callback 普查](../../crates/lang-codegen/src/ssa/unit_lower/compatibility_census/non_last_borrowed_forward.rs) 的 RCB07 Int 基础，在相同实际 incoming suffix、hidden capture、交付目标及退出合同下做返回能力代表补验。RCB08 要求具体 owning closure 的 typed return 已独立跟进；两者都不属于扩大捕获、输入、逃逸或 ABI。
- **TM-06b**：[SPEC-1448](../../docs/specs/active/1448-cb-retained-map-choice.md) / [SPEC-1492](../../docs/specs/active/1492-cb-retained-map-refine.md) 的固定 Map choice 属既定窄键值及 Unit callback return，不能把该 Unit 返回当 generic 回调结果缺陷；复用 Map 借用既有回归，不自动扩展。
- **TM-07**：`drop_planner/loan_named_region.rs`、`loan_consumer_region.rs`、`loan_receiver_region.rs` 和 `call_loan_end.rs` 及 CG `refine/subset/imported_receiver_route/int_return.rs` 中的特定类型门作为静态候选。先用单一能力替换、固定实际 lender/callee/caller 及 spans，证明同一 typed/loan 身份、结束/清理顺序与普通路由；保留错误来源和活借用负控。不得仅凭 receipt-only 结果声称默认入口支持，不打开本属非法的逃逸/返回来源。
- **TM-08**：[ADR-0049](../../docs/adr/accepted/0049-scoped-owned-int-snapshot-relay.md) / [SPEC-1043](../../docs/specs/active/1043-scoped-owned-int-snapshot-relay.md) 的 Int Copy snapshot 一跳交付及 [RCB05 具体身份](../../docs/proposals/rcb05-concrete-owned-identity.md) 是有意限定的合同；与 TM-06b 一样，仅做有限覆盖对账。更宽 ABI 或类型变体需要独立合同，不是本专项自动缺口。

核销不得依赖一个具体类型名就宣告整个能力族通过。只有标明固定版本、实际双入口、严格 SSA/LLVM 与普通 route/必要物理清理证据的合法切片才能升级对应状态；D10 全局退役还须继续使用真实消费者清册。不因本表 native 回执归整或固定语料通过而提前删除 Compatibility。

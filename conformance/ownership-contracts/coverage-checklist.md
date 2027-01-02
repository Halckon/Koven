# E2 所有权契约核销清单

> **性质**：非规范回归索引 · **状态**：in-progress · **读取时机**：核销 Unit 所有权回归时 · **唯一真源**：本页的待核销所有权契约

早期对账基线：main `dd519fc3`（#917，Guide v0.96）。语义依据为 [Guide 10](../../docs/guide/10-ownership-borrowing-drop.md)。[E3 清单](../refine-extended/coverage-checklist.md) 复用同一份源码，另记 Refine 路由与原生行为。这里不替代 [v1 Roadmap](../../docs/roadmap/v1.json) 或 [退役登记](../../docs/architecture/unit-retirement-blockers.md)。

后续独立 [E2/E3 剩余组合逐项核销清单](residual-composition-checklist.md) 统一登记 28 个候选组合、优先级和核销条件；不改变本页原历史证据。

类型能力族的有限专项条目、真实回执及待补验状态另见 [TM 专项核销清单](type-mode-family-coverage-checklist.md)，不改变本页原有分母。

## 交付状态与证据边界

[#922](https://github.com/Halckon/Koven/pull/922) 已以 `3f11e1b03f74b67e717d1ed6c1d4cc8e879fa207` 合入 main。
本清单在 main `aaefbdff1ed07a5c852f1713a600e56c27308ba7`（#929）复核；仅核销下表列出的有界切片。
2026-12-23 历史最终候选基线 main 为 `2d67cfb3122bba2565929ab12cfc1401dced9515`（前序 main `d11a337b` 的 #972 无本批文件交叠）；#969 已在 `6202aa37` 合入。后文本地增量尚非 main/PR 交付。
CF/LP/BR/FX/CB 有界核销见 [2026-12-24 本轮逐项核销与交付边界](../refine-extended/coverage-checklist.md#2026-12-24--本轮逐项核销与交付边界)。#988 已合入 main `bccbf1596a7032f36df519f79274ecb827d0c66a`，原 macOS Preview Independent Consumer 取消须与通过的作业分账，并非双宿主全绿；#991 已合入 main（见下节）；详见 [#988 已交付与后继验收更新](../refine-extended/coverage-checklist.md#2026-12-24--988-已交付与后继验收更新)，不重复累计下表历史证据。

### 2026-12-31 · E2 当前有限剩余核销清单（优先读本节）

历史本地验收所依据的 official main `5fad120a5ee3efdf84c4a8d9c311365d62d73e1e`（tree `13425ddc9e24f8f3a0c4b23910ba457c41c81e2c`，#1026 已合入；#1015 / SPEC-1576 与 #1023 已先合入）。本地主批 `9cd20b9c12613981343181036bc9ef57cc6e5a31` 初次 STOP75 未启动；随后 `0e8f79de628e11711f4440319ae4ccb4dd06cf72` 实际完成 FE 14/14，CG 编译失败，经独立修复及分树定向复验，最终本地候选 `42f60de4330138051537b5f64693d1e124f09817`（tree `f51d965e0c5275e44136c44702a6669a8b3985b6`，相对 5fad 104 文件）**68/68 个不重复的定向 selector 有实际通过证据**（原 66 加 2 个 TM03 邻控）。这是同一合流链各自精确树上的通过，不是 42f 整套重跑：FE 源在 0e8..42f 无变化，CG/CLI 按受影响路径复验。旧失败与取消/停止记录保留；验收当时仅本地窄验收，尚未推送、开 PR 或合入 main；后继正式交付见本节 #1032/#1036 对账。

本节是原 [残余逐项组合清单](residual-composition-checklist.md) 中 E2 14 行的当前调度索引，并纳入用户明确认领的 V1 真实 P0 缺口与交界依赖；原条目、历史失败和验收分母不删除、不回填，RCB 14 行仍在原表。E2 只负责真实的 typed/ownership 事实、形成/存活/结束、owner/loan/drop 和控制边合同，E3 负责消费同轮事实的 Refine/SSA/LLVM/原生交付；D10 负责 [已确认合法消费者与退役](../../docs/architecture/unit-retirement-d10-checklist.md)。类型能力族另有本地主批 `conformance/ownership-contracts/type-mode-family-coverage-checklist.md`（TM-01–08 及闭包/循环/容器/横向能力有限矩阵）；该 companion 在上述验收时尚未合入，不作为本页独立交付；后继正式交付以本节 #1032/#1036 对账为准。SPEC/Guide 语义不变，roadmap E2 保持 in-progress。

**状态**：本节局部通过只核销实际原样有界形态；`OBSERVED` 是证据定位非实施通过；普通准入、私有 receipt 和严格诊断通过不等价。只有已获用户批准的有限具体缺口能进入开发；宽邻控逐个先判合法性、留边界，无额外合同则不进入 V1 剩余开发。

**2027-01-01 本地合流定向验收（验收时待交付；当前对账见下）**：official main `6f78252494924d755a0f8bbba8418d08ebb7c19d`（tree `26ac46b7cd3edae27a5e18a9a47f1a7d8321dca4`）包括 #1025（sha2 0.11.3）、#1027（SPEC-1592 enum payload Elvis、SPEC-1593 FileSink）、#1029（SPEC-1594 FileSource / Guide v0.107）与 #1030（SPEC-1595 草案）。本地精确候选 `d95692eea1f8fdc349a9b12e05d57b9718204d78`（tree `1963bae5a29535d06ef48388c9a6b9def66c5097`）完成受影响的窄门定向验收；前一 `e6aa14998f144adcfddb37fe7ba4826bfe6504b7` 的 VPL 原生失败保留，后者仅修 VPL source gate / strict test 两文件后复验。精确 d956 CG 7/7（包含 default/feature）、非测试构建检查 rc0、native 13/13；e6aa 的未受 VPL 修复影响的 MBC-A/01/B、wrapper 及负控 native 5/5 另账（该合流链合计 18 个不重复 native selector，非 d956 全套重跑）。最新实际 Project R07 3 Refine/0 Compatibility/0 未分类，另有标准库 demand 1/1、registry 2/2 通过。**不是全量双宿主 CI、Linux FD 或全局 D10 退役通过，也不意味着这些本地候选已经合入 main。**

#### P0 · 当前有限核销（本地通过仍待交付；真实缺口优先）

| ID / 当前状态 | 具体源与证据 | 责任、核销门与下一动作 |
|---|---|---|
| #1008-P0-03 · 原样 checked host 窄 compiler-only 本地通过，窄实现已随 #1036 合入 166add | 原 638/674 B poll 原件单 owner 每轮新 Result/when 的某臂移走、某臂保留；#1015 新的 [SPEC-1576](../../docs/archive/specs/1576-v1-conditional-owner-drop.md) 为共享实现基础。私有 observer `5aca9e0f / 02be6f06` 仅证明 owner take/loan/iteration。c52 的 `p003_original_poll_ordinary_conditional_owner_paths` 1/1：两布局 Direct 原样仍 **e34 ResourceLifetime deferred**，观察到对应 actor 的 Refine/实际 authored Ok edge、同轮 payload recheck、take/impossible abort；邻接具名 Err payload 两布局 ordinary deferred=[]、Refine，真实 reason retirement；所有既定物理断言通过。 | E2 owner 复用 SPEC-1576，不重复 V1 生产；只处理批准的单 round/单 owner 的实际合同。原初次 Direct E34 为未启用条件槽的 raw 分析恢复标记，不等于公开 checked host 的最终拒绝；后继同样输入经 ADR-0053 回退重规划得普通 Basic（见下方 acf3 回执），实际普通 Refine/SSA/LLVM compiler-only 窄验收完成。错根、重复移动、活借用、相邻边界保持拒绝；不扩大一般循环或资源合流。**不发布 object、不执行 poll 或网络**。 |
| MBC01 · 已批准窄调用链，实证切片已随 #1032 合入 `811f490f` | 本地 MBC01 窄合同记录 `inout` Map 的 `requireValue` 结果直接 `.method()?` 阻断（不与另外的 #1027/SPEC-1593 FileSink 混同）；旧 f6ae 双入口 L0164，lexical Shared helper 已通过。后继同一 `value class Entry(val label: String)` 原样在本地 3cbd 普通 native 双入口通过；f285 canonical 标准图 single-like/Project-like 两布局的严格实际 FE/Refine/SSA/LLVM 与拒绝控制 1/1 通过（分树回执见下）。e6aa（基于最新 main）的严格实际 selector 1/1、native 双入口 1/1 再通过，后续 d956 仅改 VPL 两文件，该证据未受影响。批准合同涵盖 class/value class，但这里只验了 value class analogue，未独立实测 class 原样。 | E2 仅 named `inout MutableMap` 实参的确切当前 Shared source row，具体非泛型 MoveOnly class/value class 的直接 Shared member 返回 owned `Result<Unit,E>` 再紧接 `?`；同源实际 inner/outer/propagation、root、receiver、key 与参数，唯一 fresh loan 经普通 `CallReturn` 结束，不改写/消费 root。E3 实际 `SharedReborrow` → `MapRequireValue` → 精确 member → entry End → Map child End → propagation，incoming Exclusive 不 End。严格实际拒绝无 `?`（合法 Result binding）及非具名参数 L0164、已移走参数 L0131，拒绝后不发布 continuation/outer receiver；其他/wider 邻控不随本项开放。只核销批准窄形态和实测 value-class analogue，不放开一般 L0164；#1032 已合入，历史分树回执不等于在 main 全面重跑。 |
| MBC02-A · 窄 ordinary reborrow 本地验收完成，已随 #1032 合入 811f | f6ae 同形 String direct print、无/有 capture member 原先因 `inout` Map build InvalidModel；共享 Map 对照通过。e6aa 实际 `with_value_reborrows_inout_map_for_a_scoped_callback`：2 个程序各 Single/Project（String 与 value-class member 带独立 capture，含 hit、miss、重复调用、后续 Map put），准确输出与正常关闭，native 1/1。 | 实际命名 inout Map 上次级 Shared reborrow，仅同步 withValue action，既有作用域、顺序及实际正常 End；incoming Exclusive 不 End、不消费根、不扩大捕获/回调 ABI。d956 仅 VPL 修复、该原样不再重复立项。 |
| MBC02-B · 用户已批准窄同步字段打印，本地验收完成，已随 #1032 合入 811f | #1027 复写线同形新探针，Shared/Inout Map 的 direct withValue action、非泛型 MoveOnly value-class 的 immutable String primary field：旧 f6ae 双入口 check 通过、build UnsupportedNode；c766 私有 actual pending begin/normal removal 证据单独保留。e6aa 严格实际 `mbc02_inline_field_ordinary_callback_physical_child_both_units` 1/1（3 模式 × 2 布局，原形/子借用/End 与 SSA/LLVM）；native `mbc02_inline_field_direct_map_callback_runs_both_entries` 1/1（三原始同形 × Single/Project，准确 stdout）。d956 仅修 VPL 两文件。 | 仅实际直接同步 withValue action 的单 Shared formal、一条具名 inline val String field println，至多一独立 Shared String 捕获 println；同源 typed Map/field/call、唯一 current loan、实际 CallReturn End，作用域 child SharedFieldLoan 与 normal End，不改变 incoming slot/map/inout root。复用一次 Unit/nominal 索引与既有 Map/reborrow/ABI；重复/缺失/错源拒绝，不开放其他 Lambda、变异字段、两以上捕获、存储/逃逸或任意调用。 |
| VPL-01 · SPEC-1575 窄 ordinary 位置本地验收完成，已随 #1032 合入 811f | 用户明确批准的非空位值类容器字段：单个 concrete MoveOnly value-class 直接可变 `MutableList<Int>` 字段、相邻非空 Resource sibling；旧拒绝保留为有历史记录的失败，私有 source/physical 方法证明不算 ordinary。d956 实际 CG 7/7（default 5、feature 2；严格 ordinary builder/LLVM 两布局、拒绝及错根/下标/append 实参交换、一次 formation 与私有/普通邻控），非测试检查 rc0。三个 native selectors 3/3：正例五个程序 × Single/Project、下标越界先于后续实参（双 check/run，rc134、仅下标输出）、六个原拒绝邻控 × 双入口。 | 同源 actual root/item/typed nominal/direct field 和已完成 local construction 或 incoming Inout 身份；唯一 source-qualified loan、只选直属 append 或具体同源 Inout callee，单次下标求值、bounds 先于后续实参，实际 child ExclusiveInlineFieldLoan→唯一消费→邻接 End（需要则再结束 element parent），不 End incoming；实际写回、Resource 不丢失且只析构一次。非空 Resource sibling 不允许 vacant swap；不开放深投影、一般 CFG、多 formation、跨源 helper、任意字段类型、逃逸或 ABI。 |
| 窄 lexical Int writer wrapper · 本地验收完成，已随 #1032 合入 811f | e6aa `certified_lexical_int_writer_wrapper_runs_single_and_project` 1/1（四 exact 程序 × 双入口：改写同一 lexical Int owner、重复调用、可观察顺序和重命名对照）；`reentrant_uses_of_a_writer_are_rejected` 1/1 原两邻控。d956 仅改 VPL 两文件，已有原样不再重复开发。 | 单个已形成 Int writer 的同一词法直接同步 wrapper，精确 writer/owner/callee 与执行次序；不放开重入、任意可变捕获、逃逸、重叠独占借用或其他 ABI。仅批准窄原样，不从 Int 推断通用数值/MoveOnly 返回。 |
| BR-X04 · 窄普通路径本地验收完成，已随 #1032 合入 811f | 原 667e 两入口 L0162（immutable List 常量下标→两层 field→lexical Borrow），#1026 [私有观察](../../crates/lang-codegen/src/ssa/unit_lower/compatibility_census/brx04_lexical.rs) 先证明 source/address/receipt。普通候选 `aa8945c2` 合流后，0e8 实际 FE ordinary/private/source 控制与 feature 共 8 项，b60 两个 ordinary CG（包括同对象 native bounds），7d5 feature CG 1/1，42f 默认 CLI 3/3（check/build/run、bounds before read、未证明 place/live move 负控）。 | E2/BR owner，仅实际 immutable 本地根、const index 与两个已认证深字段的 typed/owned/address；E3 真实 ordinary/native Project/Single、index0 读取正确、index1 Abort，错误来源/无证据拒绝、live move L0135、反向 child End→root Drop。保留 private 测试并分账；本地原样不再重复开发，不打开计算下标、写入、可变根、逃逸或任意深投影。 |
| #1008-P0-04 · 旧树与当前合流严格 2/2 PASS，已随 #1032 合入 811f | 原 SPEC-1498 dynamic/noOuter conditional owner 和 caller-tail lexical cleanup，复用 #1015 SPEC-1576。旧 `a89d9ed15bb060c61b440536bd55b25a11277e4d`（tree `374f3baa02ce13f46b5acdbb619440b92cd4f429`，基于9d6c）两 selector 2/2；b60 合流原样再验 `p004_original_ordinary_conditional_owner_paths` 与 `p004_visible_drop_control_same_object` 2/2，保留真实 actor/caller Refine 与可见析构独立控制。 | E2/E3 同原 owner：dynamic147/noOuter101B 两布局、同源 Shared/FunctionId、条件槽与词法 owner/drop，独立实际 native 析构控制不替代原例。只核销该窄形态，不扩一般 ABI / 任意 CFG。 |
| RCB-08 · 窄 authority/body 本地验收完成，已随 #1032 合入 811f | 原 238B stored direct `move () -> Int` class 字段 ordinary build 缺口，用户批准同 concrete slot、readonly owned capture、Int/String fresh 或 clone/fresh Resource 返回合同。合流实际修复 literal temporary delivery 与非测试 cfg；c52 六项 CG 普通 intake/重复返回及严格 private 源封印、reachability、declarations、body 均过；42f 默认 CLI 六项 Copyable Int/Long/Float、fresh String、clone、fresh Resource、重复返回均过。 | RCB owner；E2 真实 capture/field authority/readonly loan、formation/result owner，E3 实际 Refine、SSA/LLVM/native、每次 Invoke 单独 borrow 结束、不同 result owner、Resource 逆序释放后 holder deinit；普通从最终同分析凭据独立提名，旧 facts-only 不取得 direct-field capability，异源/变异和 captured MoveOnly 直接移出仍拒绝。不扩大 replace/容器/erase/multi-hop 或任意逃逸。 |
| TM-01 · 窄类型能力实证切片已随 #1032 合入 `811f490f` | 旧 main9d6c 16 check 通过、Int direct/relay 4 build/native 通过，其余 Long/String/Resource 12 build 真实失败（非 FE 拒绝）；批准不捕获、零参数、一个 own formal、直接或一跳返回窄合同。0e8 FE6/6，7d5 CG exact returned identity 与同型错值负控 2/2，42f 七项默认 Project CLI 原例/拒绝/返回族 7/7。 | TM owner；E2 concrete typed T、formal/result ownership、transfer，E3 真实 terminal Invoke/Return、relay DirectCall/Return 同一结果、callable cleanup 与 caller result cleanup；Int/Long/Float、String fresh、Resource 新建及正确 deinit、同类型错值负控。与 RCB-08 stored concrete slot 不重复、不扩大其它 ABI。 |

**后继独立本地窄门（不相加至 42f 的历史 68 分母）**：3cbd 的 `map_require_value_member_receiver_finishes_before_result_propagation` 对同一 value-class analogue 实际 Single/Project native 各完整预期 stdout（四次调用，含 failed 与后续 map 写/再读），rc0；固定 `3cbd75f1f79769a2377435b6431222f8e609472e` / tree `07c14ab3ee8ac57d56b2ed0402752648ee9703b1`，回执 `e23-mbc01-r07-3cbd75f-actual-20261231-213734` identity `8dbe23334d34e2099ef50be524ebc1b6848f07bccb6599a0caab7cf983841194`、results `9f54505fcb9fb0624d424055b954766a2917840d96de64c063383986cd417d5a`、native 日志 `2a7e2cabc63245477792d9f9a8441c8b2a3befc53926dc9ccfff00a6b757d8f3`。严格 selector [MBC01](../../crates/lang-codegen/src/ssa/unit_lower/compatibility_census/canonical_std_graph/mbc01_map_receiver.rs) 在固定 `f285fb95cf450233406b1c12b3ab1549dcd26deb` / tree `a09173ede879ac9b75b861b1e6fbcfb928e675fe` 实际 1/1，两 canonical rooted layouts × 原例和三负控（L0164/L0164/L0131），保留旧失败回执；`e23-mbc01-strict-f285fb9-actual-20261231-215509` identity `5733a261af743af99ae96fc57e0d363f05f40089fb1d1de8256c5b110c1c490f`、results `456d01575a7f130f4c1616e4f84e0b7fba49ba72e0f123e6f1822661e6683361`、strict 日志 `c3d22e5d4844b05800076815450bac43501a7ebe6d40150e028f2b6293fe38f6`。均已核对原始 SHA-256，不声称同树全面回归。R07 的 FE actual grouped child End 及实际 Project 路由窄证据由 [D10 原项](../../docs/architecture/unit-retirement-d10-checklist.md#实际证据与当前剩余普通消费者) 统一签收，不另立 E2 工作。

**2027-01-01 后继实际回执（identity.json / results.json SHA-256，独立于历史 68 项）**：`e23-final-e6aa149-actual-20270101-004151`：`d632ca17ccc1292f813a77bcb1d2ed5156763e0030060bada46f75361ffba27a` / `7606a786c7af0c9006b5b74baebca69e0d18bfabaf2ce6be94c22bdd919bfa97`（CG 8/8、非测试检查 rc0、native 5/5 未受后继 VPL 修复影响，另有 VPL native rc101 失败保留）；`e23-final-d95692e-actual-20270101-005427`：`0ffca7af4bd9d2a9d10f1e202d425f099117fdaba405394576765c7f505629b3` / `95169dd09ba7be1c94ef4741ddb2e848cf0b5b1efe705ba57e89842a32736c78`（CG VPL 7/7、非测试检查 rc0、native 13/13；真实 Project R07 1/1，标准库 demand 1/1，registry 2/2）。Enum Elvis、FileSink、FileSource/getenv 相邻定向复验在该 native 分母中；FileSink/FileSource 的 lifetime/privacy 是编译诊断，不泛称双入口，严格 Linux FD 未计入。旧 #1008-P0-03 Direct 初次 raw E34 是当时恢复标记，后继真实 checked host 窄 compiler-only 已通过（见下）而非新的普通拒绝；未执行 poll 或网络。其他尚需合同的更一般跨源 CFG、多根多代、深层投影或回调逃逸仍按现有残余清单，不由这些窄实测自动核销。

**2027-01-01 正式交付对账（TM-01、MBC01、D10-R07 nested_key 的既证窄切片）**：[#1032](https://github.com/Halckon/Koven/pull/1032) 已合入 official main `811f490ff3947b981a2a17e6482db17bcc8bfc04`（tree `5dbcb5236f7c231543672e61e9606de15b649cd4`，等同已合并 head `8eb22c48bc9e2dc3e3c8b8a0ac184548d1f58aa0` 的树）。42f/7d5、e6aa/d956 是该合并祖先；TM-01 对应 thin-owned 前端/规划/Refine 与 CG/CLI 回归源、MBC01 native 与 strict CG 源、R07 strict CG 与同对象 Project 观察器均与相应原回执源码无差异。head Code CI [53069044876](https://github.com/Halckon/Koven/actions/runs/53069044876)、F5 [53069044913](https://github.com/Halckon/Koven/actions/runs/53069044913)、F6 [53069044766](https://github.com/Halckon/Koven/actions/runs/53069044766) 已完成成功；main push F5 [53078330510](https://github.com/Halckon/Koven/actions/runs/53078330510) 与 F6 [53078330406](https://github.com/Halckon/Koven/actions/runs/53078330406) 已完成成功，查询时 Code CI [53078330462](https://github.com/Halckon/Koven/actions/runs/53078330462) 仍 queued。此为交付对账，不将历史分树验收回填到 main，不把 PR/主线作业概括成全局 D10 完成或另一本地候选已合入。

**P0-03 当前本地窄 checked host 回执（非 #1032 交付）**：固定 `acf3fbf3591c47920fbfe0776903be8b322969ff` / tree `3a7828ec2439e518666e75def805546174203f28`；`e23-next4-acf3fbf-resume-actual-20270101-085909` identity SHA-256 `5c79ca02542e0ec4bbb49241e2c999267625c71ba493bf46bb51629daacb153e`，results `c5556fc310b390d50f64e767536ca9651a2e87d85fb38bd5eaa01fdacd3c558c`，feature `unit_build::tests::p003_hosted::p003_original_poll_public_host_compiles_without_native_entry_both_layouts` 实际 rc0、单 selector 1/1，日志 `963fbf9421a9eb7d4ee8a57b237d78cdbb4163e9bc3fbf06d0607628810a9ac4`、stderr 空。四 host case（Direct 638B / Alternative 674B 各真实 Single/Project）检查原样源码、同轮 typed/owned 及 ordinary `CheckedProducts::Basic` 无诊断/无 deferred，真实 poll 的普通 Refine/SSA/LLVM 验证、最终类型与拒绝 foreign source。`unit_build.rs` 既有 ADR-0053 fallback 用同源结果再规划，故旧 raw E34 不是最终 checked host 缺口；初始恢复标记及历史 c52 路径物理证据各自保留。acf3 至 abf9 原件、host 测试和 compiler-only bridge 及 FE 源无差异。该条只核销用户批准的单轮单 owner compiler-only checked host，待下一批交付；未生成或执行 native object、未执行网络/无限 poll，不证明其他资源路径或真实 Project 发射全集。


**分树实际回执（identity.json / results.json SHA-256，去重后的 68 项）：**

| exact evidence 目录 | 实际通过份额 |
|---|---|
| `e23-p0-d10-focused-0e8f79de628e-actual-20261231-181302` | FE 14；`c068f5f5211adc9c3f64711e9adcc185eda3ea095e9d0e8e421eeaad705bb4ca` / `1f91d403915f5ea48f244323d9f446b506a10f620e9acfb3b9579c3efb352708` |
| `e23-p0-d10-resume-b60fbfe403b9-actual-20261231-193611` | 未受后续修复影响 CG 9（含 BR 2、P004 2）；`e084516cade46834a847edc500a1fc4a5adb17e8c5ae0f89395336955d1d753b` / `67758952dd696968fdad2334984c3bf89e3a1bed63bbdbc88593a2b5506664b4` |
| `e23-runtime-retest-7d5de860fb16-actual-20261231-201415` | TM01/02 CG 10；`0b94e1e3452edb6eec216ea1a5d7359ce4d457705b06ad2ff484697797eb3738` / `bdf288ac15140fe87e66e5e835aa321f6ef70ec06514a9ce5deb9f4294b01719` |
| `e23-runtime-retest-7d5de860fb16-actual-20261231-201525` | BR feature CG 1；`007001fb90f4d4bad7e3b23438b2a00786f2780280c91b430fdc75c69974960c` / `13f810d066f10c73cf6cd384c81de1fcbad20e4e6418e33aa00bc0c799c80552` |
| `e23-runtime-retest-c52f0699a139-actual-20261231-202450` | CG 17（RCB 6、P003 严格诊断 1、TM03 10）；`6f653ba149d41272e2f0b4bc7388afa53befe886abec036e4014c3cf7e1b8ed8` / `e4412c56e669bdce426d6fc874bbc8f9e3abadf90517fbe0e2a467724bd82678` |
| `e23-runtime-retest-42f60de43301-actual-20261231-203052` | 默认 CLI 16、独立 feature Project 1（R07 仍 2 Refine/1 Compatibility，不是退役通过）；`86f7c5f4621f159c0a1718bf84ac0786215f63e549125be417f41f37a1d58b55` / `9bed1b587900bc9e0382c98a8dca3553b4a46679d2cee928b14d55c4838bf1e6` |

P0-04 旧固定回执 `e23-p004-a89d9ed15bb0-prebuilt-20261231-170232`：identity SHA-256 `67eb0f89b266439df839afeaabbf76bfde6c98049eba228ce8e3393e8dddd390`、results `096f4baf8c6c4550b68ada2803386154bd729d0d6c8d759fb08cd136186333c4`；两个 stdout `39996338f0e68ee86baff340459f98ab3fed2b223c130a0bf21f8cf83ebe4ebc` / `89af51963c14c5f6242581769c9c4e927ebdcec6f1eb28815e2274d3af7ec659`、stderr 空、rc0，未运行 P0-03。旧回执独立保留，不混入本次 68 项。

**历史交付与本地待验快照（2027-01-01 16:43 SGT）**：上述 #1032/#1036 窄实施已分别合入 811f/166add，历史分树实际回执仍独立，非当前主干全量 CI。TM-X03 窄合同已批准，35ea/同树6d4 已本地合流并编译，实际验证未执行；其他三类专项后继 probe 与停点（当前4/20、STOP75、后继15待验）统一见 [专项原簿](type-mode-family-coverage-checklist.md)，不据此新开范围或改写旧失败。

**2027-01-02 05:20 SGT 本地定向更新（非 main CI）**：基于 official `057d5d29`，固定 `e26de885` 的 `e23-next-seven-e26de8-actual-20270102-051556` 严格 X03 两布局实际 Refine/SSA/LLVM，唯一辅助 CallReturn Named(aux) 非条件旧值 Drop 的源、点及实际 End→writeback→old Drop→后续替换一致；`e23-next-seven-e26de8-actual-20270102-051910` 双入口原生逐字节 `kept\nchanged\nkept\n`、exit0、空 stderr，窄合同已本地核销待交付，不扩一般 Inout、嵌套、来源或 ABI。另 Elvis 条件 owner 与 SPEC1387 sibling 的 37fa 实际合法 FE 后 CG 首拒仍待窄合同裁决（见专项）；05:20 隔离候选曾移去仍失败的 Result-Elvis 与 X04 诊断源码，旧回执保留。780c/054538 X04 corrected Resource 双布局真实物理 owner/deinit、SSA/LLVM 通过（未运行 native），同回执 X03 五相邻边界 selector 实际全通过，当前交付候选恢复 X04 corrected ignored 诊断，仅隔离 Result-Elvis 并更新账本，未在该最终树重跑；生产行为源与 e26 相同。

#### P1 · 只保留实际剩余或未辨的有限组合，不重做原件

| ID / 优先级 | 有界基线及仍需核销 | 所有权、依赖及门 |
|---|---|---|
| CF-X01/02、CF-X04 · P1 对账，不另派原样开发 | 原14行清单已有 CF-X01 explicit false/branch local 57d 实际 FE/CG/公开；CF-X02 4源3sink窄项 a5/7e；CF-X04 true 裸 Return/false continuation 在667e原样行为与b6d8严格物理＋真实 Project（见[同批账本](../refine-extended/coverage-checklist.md#2026-12-29d10-helper-forwardingcf-x04br-x04-私有观察后续合流)）。仅该有限形态，CF-X04 原 Result `?` 邻控不视为已经批准生产。 | CF owner 按具体实际相邻边界对账，复用已有符号/源/Drop 顺序。不因假设扩大跨源 CFG；未观察 `?` 另作实际合法性/首门定位。 |
| CF-X03 · P1 合入证据对账 | #1026 精确 head592f 已合入5fad：ordinary exact two-user-source factory pair；前一78b3同对象6R 77B native；后继592f 5/5（同时含 R06），修正 Single、第三根、第二 factory、block-body 四个合法替代的旧拒绝断言：原样行为77B、Basic conditional owner 见证，不当成窄厂 pair 权威；两 moved L0131 保留。不能将四个替代样视为已证明 E3 实际路由全集，也不能恢复错误拒绝。 | E2/CF 该原件不重复开发；E3/D10 对替代实际 emitted route 仅在缺证时补验，保持现行通用条件槽与真正 factory authority 区别；广义 CF/三厂/一般 CFG 无新窄合同前暂缓。 |
| LP-X01/X02 · P1 对账 | 15b0/1815359 older Borrow→Break、younger Borrow→Continue 原有定向证据，主干已有源；尚未授权的 older→Return、younger→Break、双 Borrow，保持原标签假设，不自动补实现。 | LP owner 若当前真实源合法且出现新缺口，沿 [1450](../../docs/specs/active/1450-lp01-two-invariant-outer-common-borrow.md) 只做一个变量变化；每个 loan/CallReturn End 与实际 exit/header owner 角色独立验证。 |
| LP-X03/X04/X05 · P1 有界旧形态不重做，宽项暂缓 | 三同轮根 Break/Return 6166 公共两项及修正 Fold 邻控；单 invariant＋双 fresh Continue/Break 667e 两实际 Project 各7R；双 invariant 内层裸 Break→外层 Continue 3e73098 6/6、同对象5R。源和分母原簿保留，不推定当前最新树全量通过。未授权的多代 mutable carry replacement、Return/早期 `?`、任意嵌套与其他根组合不是本轮在开发的缺陷。 | LP owner 仅真实当前合流证明、原样 exit/header、代际 root、wrong/moved-root L0131、活动借用/cleanup；下一新组合须合法性与窄合同先行，不无条件推广。 |
| BR-X01/X02/X03 · P1 对账 | 三具名字段 child 真实 CG/公开；[1493 plain lexical + cursor](../../docs/specs/active/1493-plain-lexical-borrow-before-cursor.md) 普通两布局/公开、2c209 Project2R；BR-X03a 单非空 owned Node 的 `borrow var cur = next(node)` 9ca strict CG/公开原样。原主干有效窄片不再派开发；BR-X03b retained-old+rebind / cursor provider / 多同根相容性仍是待裁/宽假设，不能以既有 [1491](../../docs/specs/active/1491-cursor-direct-borrow-call-rebind.md) 赋值迁移推定。 | BR owner，先复用真实同根/来源/权限和 loan end，只有明确合法且重现缺口才另批；错源、活借用、写入 L0135/L0162/L0164 不放宽。 |
| BR-X05 · P1-C，暂缓 | Map stable slot→Packet nullable payload、跨文件 wrapper / lexical child 是组合候选而非当前已定位生产失败。 | 依 BR-X01/04；先判正确源和合法性，核错误声明、null/non-null/缺失 Abort 与 child End；不扩 Map 缺失语义。 |
| CB-01/02、RCB-09–12、RCB-13/14 · P1/P2，按 E3 与 D10 原线 | 固定 prebound Map choice 有 [1448](../../docs/specs/active/1448-cb-retained-map-choice.md) / [1492](../../docs/specs/active/1492-cb-retained-map-refine.md) 的有限合同，既有 RCB-02–07 原窄例不重复；RCB-09–12 容器存储、其他 enum/nullable、factory 多返回、普遍逃逸等未授权宽项；RCB-13/14 历史 CB-03 和真实 Project 观察按原簿。 | callback owner；E2 仅实际 formation/source/owner/loan/cleanup；E3/D10 已证原件路由不重复，CB-03 copy snapshot / 异 layout / erased ABI 不自动启用。 |
| TM-02/03/04/05/06/07 · P1，原样局部实测与剩余 | TM-02 four Result、TM-03 four Array 旧9d6c原 16/16 native；7d5 TM02 严格 CG8/8、c52 最新 TM03 CG10/10（四类型 × 两布局及两邻控）实际普通 route/End/Drop/loop exit 通过，原件不再重复开发。TM04/05 与 BR/conditional 已归同 owner；TM06/07 返回类别/具名/consumer/receiver 借用合同：eb684 实际 Long/Float 具名 Shared lender 四布局清理事实完整而 protocol3 Unsupported、named receipt 0，普通 C；详见 [TM 专项](type-mode-family-coverage-checklist.md)，后继 7b3f 同一具名 Long/Float 窄事实与 Complete3/named receipt、严格 R/R 已实际通过（default9/9、feature2/2 含 observer-off），已随 #1036 合入 166add，不重复实施。TM-X03 b7e00a 原 non-source inout 双布局 FE clean，真实独立 Shared source 与 Exclusive auxiliary CallReturn handoff、结果 last-use 已认证；后端 pre-route UnsupportedNode 在实际 borrow marker（无 SSA/LLVM），窄合同已批准且源码合流、非测试 check 与 CG 编译通过（该历史快照实际 selector 当时待跑；2027-01-02 e26 严格和双入口实测通过，见上），不重复造 FE 事实；其余精确合法同形先补验。 | 与 TM/E3 共享同一实际回执；E2 不新建 producer，真实 incoming loan/payload/root/provider/source/end、Continue 仅 element End、owner Drop 及错误负控；已验原样对应窄实现已随 #1032/#1036 合入，后续仅实际未核销材料，不扩大范围。 |
| #1008-P0-01 · 历史原件恢复，最新 main 复验由 V1 负责，不重复开发 | 同时借 entries[i].name 和 entries[i].posts[j]；旧 [V1 缺口记录](../../bench/v1-repairs/compiler-gaps.md) 的 L0164 保留为历史拒绝。V1 独立真实程序仓 Koven-Benchmarks 本地提交 `c88fb56a6b586c41ed7bfa3abaf176a0cc6581ab` 的 `bench/v1/coverage.md`（编译器与文件接口复测，1318–1330 行）记录 macOS ARM64、release 编译器 `89e1a41450f4b8f1930df0631617004b4b1e56ea` 的原样双入口运行输出 `lot42`，真实流水排序已去掉中间函数。 | 原件历史已恢复，不列为待开发；最新 main `b6ee3f14` 未取得此原件复跑回执，仍由 V1 owner 复验。E2 只协作复核 origin/loan/权限，不推定更宽组合或普遍放开 L0164；Socket 严格 Linux FD、V1 其他缺陷、E5 独立分工。 |

#### G-DS-009/010/011 · 真实数据结构缺口交接（2027-01-01，P1）

已批准有限分工；基准 official main `9a5b44f487cc8d25597dd5f12f30bf0aede32fd4`，本地独立数据结构仓 `ds-audit-bench` 的 HEAD `830d5c16f86c2ffed86c9f4f3faea1e12baed50a` 下 `data-structures/gaps/` 新记录尚未跟踪。本节按实际读取的记录登记，不把该仓的 Fixed 标签当作当前 main 实测或已合入；E3 原项见 [Refine 核销索引](../refine-extended/coverage-checklist.md)。

| ID / 当前状态 | 具体缺口与既有实现 | E2 核销门与分工 |
|---|---|---|
| G-DS-009 / P1 · 已批准窄合同，实际 FE 首拒待消缺 | `G-DS-009-container-element-borrow-or-copy.md`（SHA-256 `233be66d6a8415bf74582bc3830255f726cfb3486c944b2b6d1194b9c7f9e5c1`）记录 MinHeap/MaxHeap、SlotMap、SparseTable 的泛型元素读取 L0136/L0162；DS 原文宽能力 Deferred-V2，本轮只处理非可空、单根、稳定内建顺序容器元素的 Shared 借用结果 `borrow T from this`。 | 实际 receiver/source、元素路径与索引身份、入参源权限、结果 continuation、最后使用/End、owner Drop 与借用冲突，错源/活借用写入或移动保持拒绝。不允许可选借用、隐式 MoveOnly move、mutation 或逃逸，不扩大其他投影/容器或 ABI；E3 消费同一事实。 |
| G-DS-011 / P1 · 宽修复撤回，实际 deferred 待窄合同 | `G-DS-011-loop-return-replace-deferred.md`（SHA-256 `3d2775b618014a9926cb8992caa7db1e514f20d55e4e6f0a0397be04c3deecf6`）TreeMap `while` 内 `return replace(&this.vals[i], value)`，diagnostics=[] 但 `ResourceLifetime` deferred，独立 build 可成功；完整标准源 formed publication 可清空 borrow_results。既有 `feature/ds-audit-next` 提交 `2b532354c617774d1967e629ae907df58d3cb4f5` 仅在 `resource.rs` 加 `returned_value.is_none()` 限定。 | 不复用被撤回的宽修改；按独立窄合同分别证明直接、条件、嵌套 return 的真实 owner 移交/析构，保留继续边/backedge 及非终止移动的 ResourceLifetime 正确拒绝/延迟，复验完整标准源 borrow_results、TreeMap/collections 与 E3 实际路由和清理。历史来源非当时 official main 祖先；6ea 四诊断两布局实际 deferred，未达 CG/native，不标核销。 |

**历史 PR 对账（2027-01-01 22:03 SGT）**：official main 已进 `08b7565c0af6e9d5310e19cf9342d549b5771564`（#1042）；[#1046](https://github.com/Halckon/Koven/pull/1046) 最新 head `a5d5b85f448d5736ccecb03335beae87f3dde2e1` 仍 open、未合入，撤回了上述 `2b532354c` 宽判定修改（最终 PR 路径不含 `resource.rs`），因此 G-DS-011 当前为待独立诊断与窄修复判定，不复用被撤回的生产逻辑；前述分支记录仅属历史。G-DS-010 的旧 `receiver.rs` fallback 修改仍在该 PR 待交付，不代表 ordinary Refine 实际通过；G-DS-009 不变。三组诊断当时未实际执行。

**2027-01-02 实际补账**：#1046 已合入 ff1；宽 G-DS-011 修改已撤回，未复用。e26/051556 G-DS-009 原三个稳定 receiver field-element 形状 × memory/rooted 六个 FE 实际首拒 L0136 并有 L0162（原 `this.data[1]`），trusted direct root 控制通过；不放宽借用来源、不算 CG 能力。6ea/044423 G-DS-011 四个诊断各两布局均 FE diagnostics=0/deferred ResourceLifetime、实际 Move 事实保留、未达 CG/native；诊断通过不等于可生产。G-DS-010 e26 两布局已见实际 Queue C、Deque/main R，child loan 结束后 incoming parent 保留、SSA/LLVM 成功，未执行 native；Refine 迁移仍独立。

G-DS-010 已有 E3 专项分支，E2 只提供必要 loan/source 事实，不重复生产修改。G-DS-008 可选借用返回属 V2 L2；G-DS-012 干净 LRU 约束暂缓、G-DS-013 Fenwick 与 G-DS-006 函数值字段由数据结构 owner 走静态策略，不纳入本轮 E2/E3 实施或放宽语言边界。

上述 P1 项只核对原有限切片消缺与新的实际缺口。不得把不同树历史 PASS 冒称最后 42f 同树全量重跑或 main 已交付；晚期已合入范围的源/oracle 存在不等于重新运行。核销门：固定输入及源身份、现行 Guide 合法、ordinary Unit 真凭据与分支/退出/cleanup、原正负控制保持，E3 对应真实默认 Refine/SSA/LLVM、适用双入口、原生与同对象 observer。若实际发现新缺口，记录真实首门与批准的窄合同，之后才能安排生产；全局 D10 终态由独立清单管理。文档整理不新增 Spec，不启用 Guide，不执行任何新构建测试。

### 2026-12-26 · 当前剩余清单（按真实缺口）

主干 [#993](https://github.com/Halckon/Koven/pull/993) 已合入 `69654e12`；其后 [#994](https://github.com/Halckon/Koven/pull/994) 合入 `fd1f2497`。**2026-12-27 更新**：本轮交付线本地候选 `10a366a647988f7759f3bc7769bfc8a9da0fc9b8`（tree `8c1e93bea82f2a7701814a02e96c5dfa1803df35`，原 `e1d3e324` 基于 #994）尚未推送或合入。历史 `e1d3e324` 于 12-26 23:13 未启动定向，随后实际编译失败仍为 0/9；修正编译的 `e9a5acb5` 实测前端 **9/9**。后续实际 CG、CLI、Project 证据依下表归各自提交；不将相邻候选或历史结果伪作同树全量通过。三个已批准窄合同曾因上游编号冲突用本地编号 1431/1432/1433；另一线后续占用前两号，本轮拟再调整 CF/LP Return 为 SPEC-1437/1438，CB 保留 SPEC-1433，交付前仍需确认最新注册，无 Guide 或语义变更。 [#995](https://github.com/Halckon/Koven/pull/995) 已合入 main `d5db48e9`（Guide v0.101）；本轮本地交付已重基，新树的串行门禁结果尚待单独记录。上述局部验收仍归实际旧候选，不以旧树证据替代新树验收。

**2026-12-27 19:13 SGT 本地交付快照（非验收）：** [#996](https://github.com/Halckon/Koven/pull/996) 合入 main `ce6924addaf648742317fec07a35befab98172d7`；本地源码合流 `cfb09df416db86c5cfb3568f09e35778255f889b`（tree `b72e5e99659e9d23461f1c46c7f4f671c5b2f5e4`）已对账两侧改动，尚未推送。三项窄合同 SPEC-1434/1435/1436 的候选源码及各自回归已经独立静审并合流，尚未运行该树的串行构建、正负定向或 CI；原失败/诊断记录仍归下表的旧候选。SPEC-1433 的普通 Unit FE-only 窄凭据发布已实现源码并静审，实际门禁尚未运行，CG/Refine 消费仍待开发与独立验收；不意味着已支持三次 Map 原生调用。以下历史证据及其原分母保持不变，不把旧验证转记为当前树通过。D10 全局 Compatibility 退役仍未核销；最终编号和交付门禁仍需复核。 随后另一线的 1433–1436 已有不同实施合同，本批交付前暂重编号：原 CB SPEC-1433 → SPEC-1440、LP Break 1434 → 1441、LP older common-tail Borrow 1435 → 1442、Held 反序 1436 → 1443。CF/LP Return 仍用 SPEC-1437/1438；本段旧编号只指上述历史本地树，不改变任何合同、历史证据或实际验收，仍须交付前确认全局编号。

#### 2026-12-27 晚 · 主批 macOS 本地定向实测（尚非 PR/CI）

实际候选 `ad89acf31ef52e40634017d75f436c290e3332c6`（tree `a27e9d8c7bbb48e037c4c7375835829d69b2f9d6`），后继
`7d5d30a093dc0a0744e8397389c3c0cb100f2c19`（tree `96e8b089c68ed6eb8488f75167cc95aed7a15127`）仅修正 CLI 测试子模块路径；FE 和文档输入未变。
后者基于已合入 #996 的本地合批链。以下为同一 Mac 上串行实际选择测试，按各自输入分账，不以旧结果替代当前树。

| 实际版本及验收范围 | 实际结果（每组选定测试，不是全量） |
| --- | --- |
| ad89 · 文档、FE | `python3 scripts/check_docs.py` **2768 Markdown PASS**（SHA-256 `ee3f2862542bcccca20f1d1728b50957d5bd75c093b03b6e7526a510496ab6f9`）；`lang_frontend` 实际编译完成，定向 **16/16**，CF、单/双 outer 退出、common-tail、Held、imported Boolean、factory 正负控及 CB 普通 Unit 两项密封凭据/歧义与缺失实际行均通过。CB 两项实际日志 SHA-256 `1ef7873349f4067cae40cb5d1c2344d8d7c4253e47dd30e9ce00929025cd20c7`、`86fec97ce8dff2fe85b31f90d7552591d406b966c3ee49a0fccdde92709e73d1`。 |
| 7d5d · CG 严格物理/边界 | `lang_codegen` 定向 **9/9**，两 outer 裸 Break/older-only common Borrow、既有 Return/单 outer common 对照、Held 顺/反序、CF、imported selector、factory 与 BR nested Map child；实际 Refine、相关 SSA/LLVM、真实清理和拒绝对照按各测试确认。 |
| 7d5d · 公开 CLI | `project_cli` **14/14** 实际执行，包括 CF/BR 和 LP 真正 Single/Project 正负例；普通选择先执行 13 项，另一次真实 `--ignored` Return 测试 1/1（SHA-256 `fd515bc7ebed0dc3914b9633ed34166eeed4f7c262b733b28ae7837598ed06fe`）。前一轮该 Return 为 ignored 的日志不计通过。 |
| 7d5d · 同对象 Project | `kovenc` 私有实际 Project 定向 **4/4** 测试、5 个原生程序：Held 原顺序及反序各 2 Refine/20 B stdout，imported selector 4 Refine/48 B，factory 正常 3 与参数提前 Return 4 Refine（各 3 B）。共 **15 实际 emitted Refine、0 Compatibility、0 未分类**，对象与最终可执行身份/精确 stdout、退出 0 均核验。此为独立分母，不与冻结 13 项/164 函数或有限 ordinary 276/canonical 530 重复累计。 |

日志组摘要 SHA-256（每个实际通过日志的 SHA-256、两个空格、basename、LF，按 basename 排序后 UTF-8 拼接；CLI 排除未执行的 ignored 日志）：
FE `43533bfc258788f59f0f1778793008073e13c36e25d30019d05fc5d21b0a8121`；
CG `3e91a130698a078ba2748e05509b1562943961c637465f569812fb1556779b12`；
CLI `27de27640cf3e84cce89fd9fb40d64dc8eb53544b0073162cb89744acadfdc3c`；
Project `910c8f7b84aafa358347c5e37e26de7da687a606f97c8004e0aebc5a8216e9a4`。
原日志由本地串行验收证据归档保留，不在库内复制。

7d5d 实际 diff/格式门禁通过（两空日志 SHA-256 均为 `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855`），Rust 行数门禁通过（4949 个手写 Rust 文件，3 个既有例外仍记录，SHA-256 `457c4bd5e1d1aa2b38c66e7425a2d2e2093411d2a71213232dfa9f4d33453a09`）；直接依赖门禁通过（8 members/7 allowed edges，非传递/lock freshness 验收，SHA-256 `9f312df7badc20486f2502f507f0e6e8f1c58edbfd514ce32fd3b0d5ced16701`）。workspace all-target check 实际通过（SHA-256 `57280b9e987b77aba8de07b239b58fcbe542ca55fa39bf80e8871dcbef22213f`）；严格 FE Clippy 实际失败 3 项（unneeded unit、collapsible_if、missing_docs，SHA-256 `74100c4f6aaa83bebabb11076248339f09d13f36cf9ced977d07e6708fdaa84d`），本轮因此停止，CG/CLI Clippy 与普通 CLI build 未执行。需修复并验证后继候选，不能称本树可交付；本账本文档门禁待后续同树执行，远端尚未提交/CI 尚未运行。SPEC-1440 CB 本次仅 FE 普通凭据发布实际通过，CG/原生三次 Map 调用尚待独立实现验收；SPEC-1439 游标属于后续独立批次，未纳入。D10 全局 Compatibility 退役、全量双宿主及正式交付仍未核销。

#### 2026-12-27 晚 · 主批后继实际定向与构建门禁收口

`3484c9c0d90db943994ffc7d42731fefcfb330d9` 修复上述三条 FE lint；后继 strict Clippy 到 CG lib test 实际失败 4 条 `collapsible_if`（SHA-256 `0ab0ffed7ab358cc8988158a39f3123a15e451bea6a6aad56e5946c7f8635006`），未跳过门禁。最终代码候选 `698b3cc1b053da2acb588d76ae8b4a39db2e1665`（tree `496d74df061c472d7f983f88e9a2d79ed3f34ec4`）仅机械修复两个 CG test-only physical oracle lint，普通代码路径不变；它与 7d5d 之间除上述三处 FE lint/文档及两处 CG oracle lint 外没有其他变更。

- 698b strict affected Clippy **PASS**（SHA-256 `cec6ab35d9b07a47c99c79b26d7e784854440eb12e124fa4ec89b60e3091c21e`），普通 CLI build **PASS**（`ec11fc1140b76e6ac20dce80a010e7db9b0971d7174f2851574f6e21f9c3eb5e`），workspace all-target check **PASS**（`1a958e6412e83b2f493b305584495abb281ec49728178f1e0e0f2b125d100955`），文档结构 2768 Markdown **PASS**（`ee3f2862542bcccca20f1d1728b50957d5bd75c093b03b6e7526a510496ab6f9`），fmt/diff-check **PASS**（两空日志 `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855`）。此前行数/直接依赖门禁仍归实际 7d5d 输入；本次未重跑。
- 698b FE fresh test build **PASS**（`038ae53651fc85fc5cfe8960ee609cc9449a950ec1ff7f3cd972a488e27ca6a2`）；受影响已执行定向 **3/3**（0 ignored）：普通 CB receipt positive `fe382bea5bdf7cc1a99a22ad3b5def9293483f5e4fe29eb861f5d384bc460e0e`、missing/ambiguous negative `86fec97ce8dff2fe85b31f90d7552591d406b966c3ee49a0fccdde92709e73d1`、CF guarded raw owner joins `0f57a4c68cdc6ec913809280d420ac4caa6932fee2b01905c56bc20224d5c67b`。
- 698b CG fresh test build **PASS**（`454ba55999d0fceff3cd4fc4e5eca7f0c137191ca86b43feece5d90df1e60904`）；实际 `original_and_argument_return_retire_exact_factory_owner_once` **1/1 PASS**（0 ignored，`2978f0b5e70c9f215796459a86da4d7c2d842d5ceb804d6ccf208348f27daa90`）。CB future CG physical oracle 仍忽略，未计通过。

以上为修复后的受影响实际回归和门禁；不与 ad89/7d5d 的 FE16、CG9、CLI14、Project4/15 emitted 任一分母叠加，不称旧所有用例在 698b 重跑。SPEC-1440 仅普通 FE receipt 支持，CB Refine 与 SPEC-1439 future 独立批次不在交付范围；未退役全局 Compatibility 或关闭 SPEC-0341。主批本地代码验收已收口，本次账本为纯文档后继，需最终同树文档检查；推送、正式 PR/双宿主 CI 尚未发生。

#### 2026-12-27 晚 · #999 当前合并候选本地复验与私审修正

原已发布的 [#999](https://github.com/Halckon/Koven/pull/999) head `f94507f7` 因 #997 合入而需同步。复验基线为官方 main `6669b4dde0e37ebbe48917d18a278c57de62f101`（Guide v0.103）；本地两父合并 `45362c62` 保留两线实现及历史证据，实际 Markdown 结构检查 2807 文件通过（SHA-256 `716ab99886e0392762d7ece2fc81351cf7c43fe81809f49e8b5a08e51c93c669`），fmt/diff 均通过。此非此前 f945 旧基线的重复累计。

- 修正私审 P1/P2 的本地 `9867eda6ae5dbcce3d8cec49b3fa681346c60154` 实际 fmt/diff、Rust 行数（4959 手写文件、3 个既有例外）、直接依赖（8 members/7 edges）、workspace all-target check、strict affected Clippy、普通 CLI build 均通过。后四项日志 SHA-256（依次为依赖、workspace、Clippy、build）为 `9f312df7badc20486f2502f507f0e6e8f1c58edbfd514ce32fd3b0d5ced16701`、`5e13c0466f636c0c5e69c7ea6f948c166c0836218af46a15a77f7e72d6e1d81f`、`af32f9d9213aa4b1dcb1d51d5b563f558d20c2156f48faa7961a06bab661361d`、`b8e1365d45201ee93fd3eabb9149381be0f31b5acfc528af8e9cae9470be118d`；行数日志 `ac58f6154b75001366f65a2babfb3b4bd326967d1f60fdfb8eb50e06feb46fb2`。
- 9867 新基线定向实际 FE **10/10**、CG **9/9**、Project CLI **8/8**、native CLI **2/2**，原型/反序 held、imported selector、factory 四项真实 Project 观察 **4/4**（5 份 Project / 15 Refine、0 Compatibility/未分类，实际同对象及精确输出）；上述分母独立于历史受影响回归。按日志文件名排序，以每行 `sha256  filename\n` 的 UTF-8 清单计算各组 SHA-256：FE `ab0c2d13320082eca6689035610ed9e7d844d1823c80716d614c07b9d1c42f18`、CG `9b9613b28a4b12f2c752be5d78864b3667a5bb75e1b5b2d704da35067cf17166`、Project CLI `4cc049a4ef4b91fc1e12ac0802da431abe5a7cfda065a5f6161865afbc369850`、native `5eb986f3a4299f84d496d3dd4c523e2a3ad921c8a09e7ff53fad48afb9300822`、Project 观察四项 `c3fad3c14fe1f89d4120af147158ced93c87b898fe1c74033428cf52919cd956`。
- P1 后续 CB Refine 原生正例 `prebound_map_callback_choice_is_lent_on_hits_and_misses` 确认列于默认 ignored inventory（SHA-256 `77672b564d310bc080c5688fd3879f6d0a4c8a4872d215d2d5e1bfbbd11d8f52`），不计通过；现行 SPEC-1440 仅 FE 窄凭据，存活捕获跨 miss 的实际 L0135 负控仍通过（`a01362d66553f3cc21eae174e6ddcddddbb0e7aa89521e6dcd2158a7d444af5c`）。未开启后续 SPEC-1444。
- P2 的独立真实跨源生成实例控制在 9867 **0/1**（`fa08dd0d706ad119989b7c4e9fbe3d353f669e7d3024170e6fc4bb9903ab4f3a`）；诊断专用 `d16811b0` 保留真实 reducer 输入仍 **0/1**（`5ebb3291ff25884b70faf8087ee33766617f8a27c8b6bcf78d85509ac66b3f06`）。实际 Worker 发射已为 Refine，但未认证的来源不能分类：具名借用函数 Modified AST 根 span 不等于解包函数 owner span。最终 `ce22a8f82eb7717330edbd0bebf6412d19b22595`（tree `7207640dac3e928ab7dcc9ca64fef92f568a996a`）仅两处 cfg(test/observation) 文件调整，保留一般来源及 lambda 边界，只认证真实同源具名函数根；移除临时诊断打印。实际 strict feature Clippy、feature test build 通过（SHA-256 `e5b8545af3f3752d5d126241425d3d5b051aeb074a19d2fcb5b75a3b5e6afda7`、`1791f0dbf1acd3ce973e5e997f9c2ce42d774e0448b254fb34f6280ecd530549`），fmt/diff 通过；明确执行 ignored control **1/1 PASS**（`ed9381a51c473190402458cbb7c328c5b2f53b491933a211c837421cb46b7e16`），8 Refine / 0 Compatibility / 0 未分类，8 个 reducer 错误输入对照拒绝。真实 Worker SourceUnit1 根 Item47、解包 Item46，lowering span2956..3076、owner span2963..3076，认证实际跨源入边；同对象 20592 B → 执行文件35720 B，stdout 6 B 精确、exit0。此独立第六份 Project 不累计为冻结13或旧证据。

ce22 相对 9867 的普通编译路径、FE/CG/CLI 其余定向测试及文档未变，仅补受影响的 observation 测试/严格 feature 门禁，未重跑历史所有测试。此次账本仅记录本地已执行结果，最终纯文档后继结构检查、#999 更新推送及远端 CI 尚待完成；不宣称合入或双宿主全量通过，不退役 Compatibility 或关闭 SPEC-0341。

#### 2026-12-27 晚 · 交付编号行政对账（不改变实施合同）

#1000（`36b8207c`）已使用 1438–1443、1445；V1 独立分支 `6d829a01` / `f0814764` 已分别使用 1437 / 1444，#998 使用 1433–1436。为避免同号不同合同，#999 当前六项活动 Spec 改号：CF-01 1437 → 1446，LP bare Return 1438 → 1447，CB FE-only 1440 → 1448，LP bare Break 1441 → 1449，LP common-tail Borrow 1442 → 1450，held reverse 1443 → 1451。历史上文及表格证据仍标记当时所用的旧编号，所有实测 SHA 与分母不变；表格活动链接指向新号。后续独立批次 cursor / CB Refine / BR-X02 原 1439 / 1444 / 1445 暂拟 1452 / 1453 / 1454（#1002 合入后已重新核号为 1491 / 1492 / 1493；已合入的 1446–1451 原样保留），交付前另行核号，未纳入本 PR。此次仅编号、引用、生成索引和既有测试注释/ignore reason 行政同步，不改变 Guide v0.103、语言合同、测试选择或忽略状态，也不是新的实现或验收。

| 顺序 / 条目 | 已知真实缺口与当前证据 | 下一条核销条件 |
| --- | --- | --- |
| P0 开发 1 · CB-01/02 [SPEC-1448](../../docs/specs/active/1448-cb-retained-map-choice.md) | `e9a5acb5` 实际两布局三处 Map 调用的 receiver/key/action 九条已登记及实际移除动作；独立分支 `30aa89af` 的 planner-owned 与实际源身份测试 **2/2**，原样/重命名/反序 × 两布局 6 正例，未支持条件 × 两布局 2 负例。捕获形成、实取 holder、互补退役、注册与移除一致、selected 实际唯一末次 Drop 与两个捕获根后续 Drop 均有真实观察；普通公开 retained/conditional/map-choice receipt 仍为空。此为测试专有证明，未进入交付线，不是普通功能支持。 | 仍需最小独立密封投影验证和普通生产凭据发布，再机械 Refine → 真实 SSA/LLVM 六调用点、十六路径、双入口输出/L0135 否定对照；仅三次同步非逃逸 Map hit/miss/hit，不从空 pending、end span 或合流语法制造事实。 |
| P0 开发 2 · held String 循环内反序邻控 [SPEC-1451](../../docs/specs/active/1451-held-loop-reversed-shared-prints.md) | 原循环内第二次打印 held 及耗尽后读取已本地核销（见下）；**合法反序**在 `352d04f1` 两布局实际 Compatibility/SSA/LLVM 通过，`10a366a6` 实际 Project 同对象 **1 Refine / 1 Compatibility / 0 未分类**，f 仍为合法回退，main Refine，精确 `outer\nloop\nouter\n34\n`。 | 仅该反序实际缺口，窄合同已批准，先核实 checked/pending/实际短 loan 结束与独立 provider/held 清理，尚待实施与验收；不得以原顺序或一般循环证明核销。保留真实 fallback detector。 |
| P0 本地核销 · imported Borrow Boolean constructor selector | `e9a5acb5` 两布局实际 raw/published 正例及非 selector/参数位/作用域负控通过；`08913699` 严格 CG 1/1，实际唯一 child SharedReborrow、CallReturn End、prefix 先求值及两退出臂，incoming loan 不结束；`352d04f1` 实际 Project **4 Refine / 0 fallback / 0 未分类**，同对象精确输出 48 B。 | 待最终交付与受影响门禁；仅原单 Borrow Boolean 直接 selector，不放宽其他借用、提前退出或 ABI。 |
| P0 本地核销 · held String 原循环内及耗尽后读取 | `e9a5acb5` 两布局实际短 child loan 结束（无提前 owner Drop）；`352d04f1` 修正严格物理 oracle 和独立 routing **2/2**，原顺序 Refine/真实 provider/guard 与唯一 suffix Drop；`10a366a6` 原样实际 Project 同对象 **2 Refine / 0 fallback / 0 未分类**，精确 20 B 输出。 | 待交付；反序邻控仍为上列独立合法缺口。 |
| P0 本地核销 · immediate owned factory closure `make(Data(10))(4)` | `e9a5acb5` 实际正常/实参提前 Return 及 pointer、nested initializer 负控；`08913699` 严格物理与 nested 拒绝各 1/1、两布局验证；`352d04f1` 实际两个 Project 同对象（正常 3 Refine、提前 Return 4 Refine，含两个身份独立的实际 generated PlannedThunk），零 fallback/未分类，各精确 3 B 输出。 | 待交付；仅独立不可变 initializer 的真实临时环境退役，不开放父表达式、一般间接调用、存储/逃逸或新 ABI。 |
| P0 本地核销 · CF-01 [SPEC-1446](../../docs/specs/active/1446-cf-guarded-complementary-resource.md) | `e2e2054` 实际 FE 1/1、严格 CG 1/1（两布局 prepared Refine/SSA/LLVM 与三条 Drop 顺序）；`08913699` 公开双入口原样及 L0131 负控 **2/2**。 | 待最终交付；不重复已过实体、互补清理基础和本批公开定向。 |
| P0 本地核销 · LP-01 [SPEC-1447](../../docs/specs/active/1447-lp01-two-invariant-outer-return.md) | `e2e2054` 实际 FE 1/1、严格 CG 1/1；`08913699` 公开双入口真实 bare Unit Return 两 invariant outer + 一 fresh carrier 原样/两个移动根负控 **2/2**。 | 待最终交付；相邻两 outer + Break、common-tail 或一般跨轮均分账。 |
| P0 交付 · BR-04 | `73c69dad` 同根 Table → bucket → values → Packet.text 四项独立本地实际定向 4/4；[已有完整账本](../refine-extended/coverage-checklist.md#br-04-两层具名-map-字段与-packet-投影-child本地-73c69dad)。尚未交付主干。 | 保留既有四项证据，仅核对受影响交界及交付，存活 child 的 L0135 不放宽；更深或跨源投影须实际合法缺口。 |
| P1 单独组合 · LP-01 两 invariant outer + fresh Break [SPEC-1449](../../docs/specs/active/1449-lp01-two-invariant-outer-break.md) | 独立 ignored 诊断 `6ac4a827` 在 future-only `8ed7c9db` 原样正例 **0/1**：零轮、移动及保留 Break × 单文件/Project 六组合的 check/build 全部 deferred ownership codegen facts，无产物、无 native；两个移动 outer 的负控 **1/1**，双入口真实首个 L0131 且无产物。日志 SHA-256 `9762388c6622cc6fae61877bb0bbe9c1175878d3530e3d38f17ec295e816d837`、`807d8de3bdd4a50f24842830f662e6726d7dd42135f4814adb70a5cf9c6922f0`。不在当前交付线，原 Return 合同 SPEC-1438 只授权 Return。 | 已确认具体合法前端缺口，窄实施合同已批准，尚待实施与验收；不据现有一 outer 的 Break 或两 outer 的 Return 推定功能通过，保留 L0131。 |
| P1 单独组合 · LP-01 两 invariant outer + fresh Continue / common-tail Borrow [SPEC-1450](../../docs/specs/active/1450-lp01-two-invariant-outer-common-borrow.md) | 独立 ignored FE 诊断 `6f9e70b0` 在 future-only `8ed7c9db` **1/1 仅诊断成功**；两布局实际 Shared older S8、call e39/arg e38，ResourceLifetime e36 deferred，无公开 End/root Drop/paired receipt（UNRESOLVED），负控实际首个 L0131 478..483。日志 SHA-256 `c3335f0360aaedbacece19c09718b1bc3bbdcfebc1aaf915c5ab2d0bc1ec3478`。原两 outer 源仅插入循环内同步 `show(older)`，非 SPEC-1438 Return 扩展。 | 已确认合法组合缺少密封证明；窄实施合同已批准，尚待实施，再实际验证真实 loan end/两根及 fresh 清理、双入口，保留 L0131；不将诊断成功当作功能支持。 |
| P1 边界 · 更广 CFG/多代多根/深投影/回调存储、返回、逃逸 | 各有既有基础但无一般性授权，不列为无条件新增实现。 | 核对既有分支、实际合法反例及合同；保留 L0131、L0135、L0137、L0164 等拒绝，不将有界改进误作任意组合。 |

另：`08913699` 对 #994 受影响 Project dependency order/graph 定向实际 **4/4**，CF/LP 两项合计公开定向 **4/4**，不是全量回归。后继独立 Project 证据见 [E3 当前四个已定位缺口与后继验收](../refine-extended/coverage-checklist.md#2026-12-26--当前四个已定位缺口与后继验收)。下方历史账本原候选、验证及失败记录仍保留，不作为本轮状态。

FX-01 的 grouped Borrow recovery 窄片已有 `c008371a` 实测通过（下表及 E3 原日志）；N09 原借用标量直接条件及 SPEC-1408 的 C1 两层判空窄片已有既定证据，后者随 #993 交付，不再重复开发。严格 Linux FD 为独立 Socket 线；D10 余项见 [退役登记](../../docs/architecture/unit-retirement-blockers.md) 与 E3 同对象路由证据，不计入以上新实现缺口。

### 2026-12-25 E2 当前对账

- **主干交付边界：** [#991](https://github.com/Halckon/Koven/pull/991) 已合入 e40f70ad1ec6599637ecd33e05cae3db30aef7ca，与交付 head 558f77d0 同树。原 PR Code CI 的 macOS 取消与 Linux/F6 通过仍分账，不算双宿主全绿。其后 [#992](https://github.com/Halckon/Koven/pull/992) 合入 127ac7f784cc437371824f0f7dd882f6d7856c58（tree 1b4d224667966ee44c0e9e31f2b57b8c269fdbdc），属于另一路 V1 交付。下面旧基线本地证据不自动成为 #992 主干证据。
- **CF-01：** 四 live owner 原两镜像的历史真实缺口已由本地 97fff8acd3d293aa24a7914a59f0813405a1c4bb 定向 5/5 核销；第五 live owner 初次诊断 84b7d018 仍为 deferred、Project 无 object，后继本地 bfa40b3f4a569c2b19eb056a53f968c761e757f0 7/7（含两 gate 与其他对照）验证两镜像三实源码 Project 互补 receipt、真实三个 peer 逆声明清理、原生精确输出；Single 明确拒绝该 receipt，重复移动 L0131 的 check/emit 拒绝且无 object。此仅为该本地 Project 切片，不授权更一般跨源 CFG、任意根数或 Single。在 #992 的退出清理交界上尚待本次确切候选复验。
- **N09：** #917 既有 receiver 借用返回维持已交付。后续 borrow val 标量在 caller 条件表达式中的组合曾在 84b7d018 两入口 run UnsupportedNode、bfa40b3f 两布局在入口前拒绝 kept == 42；旧 e40 基线的本地 1797354f2a11f8cc14c87dc5fef183bf1872583f 已验证该原样两公开入口 native 和 L0135 同根存活负控；两普通 Unit 布局实际 Refine/SSA/LLVM（各原诊断/原生 selector 1/1）。这是本地有界修复，尚非最新主干交付；确切证据见 [E3 当前对账](../refine-extended/coverage-checklist.md#2026-12-25-当前对账与历史本地验收)。
- **剩余：** LP/BR/FX/CB 仍以既有有界证据及原负控为准，更多根、跨轮/跨源、多层回调和存储/返回/逃逸不随上述局部完成而核销。[SPEC-1376](../../docs/archive/specs/1376-v1-n03-nullable-when-arms.md) 已将可空 when 非空臂接入普通判空视图；该 Spec 明列仅一臂移走带 deinit 的资源且后续继续的前端 deferred 边界，仍属 E2/E3 条件析构，不能据 N03 的已交付范围宣称全部 E2 退役。

- **C1 · 两层判空内非对称消费：** 本地 `2015a8ed` 原 CLI 负例同源两布局的 prepublication planner 实测：内层 true 移交/false 保留两状态在实际合流后失去该 retained owner，出现唯一内层 `ResourceLifetime` marker；外层空值分支的原 wrapper 在实际 settle/merge 之间形成 concrete Named `BranchExit` drop。最终分析仍 deferred，普通 drops 与 prepared receipts 均未发布。这里只核销原始门禁定位，不是新条件析构能力；独立 draft `7b93675b` 经独立 FE/CG 复审并于 2026-12-26 04:26 SGT 获用户明确批准，形成 [SPEC-1408](../../docs/specs/active/1408-c1-nullable-lexical-resource.md) 的窄实施合同；其后确切本地实现与定向验收已完成：`9ce3f760` 实际12/13（唯一失败为负例类型错误），只修该负例的 `fe13d593` 实际 FE 1/1、两布局 raw 及 sealed receipt、marker 保留、原 null-edge row 替换、普通 validate 仍拒绝；公开两入口原样及 L0131 负控和 CG 实际两同型合流/词法清理均归前树通过。详见 SPEC-1408 §7；本窄片本地核销，主干交付及最终其余验收未完成。证据及历史树分账见 [Factory 与 held owner 实测](../refine-extended/coverage-checklist.md#2026-12-26--factory-凭据收口与-held-owner-实测)。

### 历史验收分树证据

下列定向结果仍归属历史 PR 候选
`3a25cfd14fa5b48c096bf9c2b5d130243e590257`，基线 `c073a06954da56174d26c2ce40f44c3f9e2bc463`。
该树的本地合流定向 16/16，包括 inout 子 loan 清理 1 项、safe member/call 与 Elvis 14 项、
M09 内层退出 1 项；这是新主干交界的测试，不是下表各行全部复验，也不替代
[该候选的远端 CI](https://github.com/Halckon/Koven/actions/runs/50459219519) 或后续合并候选的验收。
下表区分既有语义/架构依据、分片的历史验证、已合入范围及仍未核销的条件；
[SPEC-1043](../../docs/specs/README.md#spec-1043) 只覆盖 CB-03。

### 为什么这些窄片是补齐既有实现

- **BR-01/03 与 BR-04**：producer 的来源不变，仍为稳定的唯一 Borrow 参数或真实 Map receiver；实现补齐 caller 的已知实参根／同步交付，不改变 Guide 10 禁止从 callee 的局部 owner 或 `own` 参数返回借用的规则。
- **M09**：Map 同一分量的空值测试只读取已有 provider loan，不创建从 Map binding 借出的新局部；内层 `break` 只结束内层循环，外层 provider 原本就应活到外层循环的实际退出。
- **LP-01**：作用域结束时按逆声明顺序析构仍拥有的资源，已转移值由接收方清理；同步回调共享 loan 先结束。将现有三条规则组合到已证明的实际退出边，不引入新的析构顺序或逃逸权限。

在已核对的窄片内，没有发现需要改 Guide 的语义变化。编号 Spec 没有逐项列出新回归组合，不等于缺少语言授权；若按仓库规则将本批某片作为新增功能而非故障修复交付，须先落实其实施合同，不能以 SPEC-1043 替代。

### 历史本地合流证据

`7f11d831a332321e1bb8737217fb989ce448e74b`（tree `ce148c0bdbcf8eebe3dea4ba2c26c02c2d476634`，
基于 `d01aad7a`）一次定向 4/4：N03 词法递归借用、M09 内层 while/break、CB-02 命中与未命中、
LP-01 实际边两根清理，均为单文件及 Project 原生入口。更早独立 E2 `49f71050` 的 22/22 与独立 E3
`60cef3ff` 证据保留，未在合流上重跑。上述是历史本地验证；这些 SHA 不作为现 PR 或最终合并候选的远端证据。
编号或现行语义基线不等于本批正式验收与归档。

同步 #917 后的实现头 `a7cf79a3c251c514e25142f496a663d232fa7b80` 在 `dd519fc3` 实测
交界用例 3/3：Map 真实槽位直接借用、泛型 receiver 的单文件/Project、owned 形参的
索引越界/仍存活/错误来源保护。未重跑旧 4 项，不修改上游 N09 或 q17；此文档不算新的实现验证。

| ID / 优先级 | 当前证据 | 下一条核销条件 |
|---|---|---|
| E2-BR-01 / BR-03 · P0 | [Guide 10 普通借用结果](../../docs/guide/10-ownership-borrowing-drop.md#普通借用结果与显式局部绑定)、[ADR-0029](../../docs/adr/accepted/0029-ordinary-borrow-result-continuation.md) 约束唯一非 owning 来源和 caller continuation。实际 producer 是 `borrow xs`，局部 owner、`own` 与 Shared 形参是 **caller** 侧实参根，不新开从自身局部或 `own` 形参返回借用。历史 `49f71050` 的 `project_cli indexed_borrow_return` 12/12。 | #922 已合入；本轮是有实调调用方、真实 List 索引/字段来源的双入口窄片。错根 L0162、无见证或仍存活 L0164、越界 Abort 保留；不含 receiver/q17。未找到明确覆盖此生产交付切片的编号 Spec。 |
| N09 / P0 | [#917](https://github.com/Halckon/Koven/pull/917) 已单独合入 `dd519fc3`；主干路线图登记 done，`q17_generic_class` 晋级 run_ok。 | 保留上游 N09 与 oracle；本批不重复实现或验证，不以旧的本地报告签收新合流。 |
| BR-04 · P1 | [Guide 10](../../docs/guide/10-ownership-borrowing-drop.md#普通借用结果与显式局部绑定) 已规定同步 Borrow 参数和同源包装转发；[Guide 12](../../docs/guide/12-collections-destructuring.md) 与 [SPEC-0288 §2.7](../../docs/archive/specs/0288-map-native-execution.md#27-requirevalue-的-generic-receiverslot-借用闭环) 规定 `requireValue` 真实 occupied slot、确定 Shared loan 与 missing Abort。历史 `49f71050`：`project_cli map_borrow_return` 5/5，前端直接实参 3/3。 | #922 已合入；仅有界同步 Shared 转借，保留 missing 先于 dispatch、L0135/L0163/L0164；不与 SPEC-0333 或 C9 混用。SPEC-0288 是真槽位和普通交付基线，不把历史证据当成本次组合的签收。#958 的直接 Map 字段已合入，不重复开发；新的 Shared child 跨调用使用后才消费宿主及存活时拒绝消费两项（`e77c2381`）在本地合批 `a59bc071` 实测一过一失败：真实 child 存活时仍拒绝消费 L0135，正例未闭合；后继 `9b878033` 的 Unit 诊断（修正 Pair 夹具）已实际核对同源 parent/child、先 child 后 parent 结束和前端准入，Legacy/Unit 实际 lowering 在前置 Pair 表达式拒绝；后继 `490e0024` 单变量 parent-only 对照实际 rooted Unit 两套准入均 Ok 且成功 lowering，当时 child 路径仍失败。修正合流 `8fcdbc4d` 已实际通过原 child/parent Unit 准入及 SSA、原 child 正例双入口、L0135 与邻接负控，见 E3 增量账本；此窄片本地验证完成，未交付 main，不能核销一般字段投影。 后继 `73c69dad` 的独立原始两层具名 `Table.bucket.values` + `Packet.text` 词法 child 组合已实际 4/4，通过双布局普通 Refine/SSA/LLVM、公开双入口原生及 L0135/邻控；见 [BR-04 最新增量](../refine-extended/coverage-checklist.md#br-04-两层具名-map-字段与-packet-投影-child本地-73c69dad)。仍为本地窄片，非 main 或真实 Project 同对象路由核销。 |
| M09 · P1 | [Guide 10](../../docs/guide/10-ownership-borrowing-drop.md#循环体内的借用局部) 保留外层 loan 到真正退出，[Guide 12](../../docs/guide/12-collections-destructuring.md#整数-range-与-map-的独立迭代合同) / [SPEC-0331](../../docs/archive/specs/0331-map-borrowed-iteration.md) 定义真实 Map 双分量和 provider。历史 `3f0bd642` 的实际 `when/continue` 保持；候选 `3a25cfd1` 的 `map_tuple_string_presence_inner_while_break_preserves_outer_provider` 双入口通过。 | #922 已合入；同源可空 String 分量的 presence 与内层退出组合，保持外层 provider；不新增从 Map 解构 binding 建立一般借用局部的权限。SPEC-0331 的基线不替代此组合的交付依据，未找到直接覆盖的编号 Spec。 |
| E2-LP-01 · P1 | [Guide 10](../../docs/guide/10-ownership-borrowing-drop.md#双轨析构策略纯内存与资源类型) 规定资源退出清理；[SPEC-0943](../../docs/archive/specs/0943-conditional-resource-observation.md#net1-使用方的条件资源编译跟进) 是同源资源、条件消费和真实出口的实施基线。历史 `b5dd2963` 的本机 5/5 含同轮 `peer`/ `item` 和同步回调；CLI 选择器 `mixed_loop_retained_callback_orders_the_peer_on_each_actual_exit`、`mixed_loop_retained_callback_peer_does_not_validate_a_moved_generation`。 | #922 已合入同轮双根；#969（6202aa37）增加有界三根同轮，见下方单独证据。双根正常落尾/continue 的保留与转移四边如后表；L0131 必须仍拒绝复用。SPEC-0943 不授权一般循环、更多根、跨代际或任意回调组合；未找到直接覆盖此双根回调组合的编号 Spec。 |
| E2-CF-01 / P1 | 本地 `6c149ca7` 的单文件定向 1/1：原样与镜像两次原生运行均按预期退出和逆序清理。该树的 Project 原样曾在宿主入口报 deferred；后继 `27634d91` 按单一生产用户 SourceId 接入，独立 Project 原样 1/1（精确 stdout、空 stderr、无临时产物）。历史 `f887d35a` 的合流后复用对照两入口均报 L0131、无可执行产物。 | 两项来自不同本地候选，不是同树双入口、远端 CI 或合入证据；合流只复验受影响交界，不重复原样验证，不开放一般控制流或跨源所有权。另有当前有界 local + sibling 两源码组合：`0c0dc1b2` 的两种 source orientation 已通过私有实际 Project prepare receipt/准入及公开 Project 原生，仍未交付 main，见 E3 增量账本。 |
| E2-CB-01 / P1 | 本地 `291cffc7` 有界原样逐臂捕获、两真实 incoming Shared 形参、两外根保留到合流后普通成员读取清理，定向 6/6（FE 3、真实 Unit Refine 两布局 1、公开双入口原生 0/1/2 次及 L0137 逃逸负控 2），workspace all-target check、三 crate strict Clippy 通过。详见 E3 增量账本。 | 此窄片待最终合批/PR；不开放一般预绑定选择器、更多捕获、存储/返回/逃逸、跨层转发或任意回调计数；跨轮组合仍依赖 E2-LP-01。 |
| E2-FX-01 / P1（有界本地已验） | 既有 CLI 同/兄弟文件 L0084、无可执行产物；早期 `df8607ad` 未验。后继 `c008371ae39c1e52bcd4024c4888af37dcc1654e` 的 run-c008371a/12 `unrelated_type_error_revokes_grouped_borrow_handoff_and_transport_in_recovery` 实际通过：同/兄弟文件 L0084、健康 grouped Borrow 真凭据，错误路径不发布成功交接/运输。[E3 实测账本](../refine-extended/coverage-checklist.md#2026-12-24--本轮逐项核销与交付边界)。 | 仅核对实际受影响的交界与待交付，不重复既有 CLI/FE；任意 indexed recovery、任意错误及一般 Unit 能力不随本切片签收。 |

本地合流候选 `c955ce0d` 的三项定向已通过 3/3，不含独立 CF-01，也不是双宿主或全量验收。LP-01 独立本地 `4dc5f07a` 的 `mixed_loop_retained_callback_orders_younger_peer_before_carrier` 定向 1/1：原例与 guard-2 分别通过单文件与分文件 Project（共 4 次运行），精确 stdout、空 stderr。此结果只属于该独立候选，不覆盖合流树。BR-01/03 与 BR-04 优先复用既有同源/错根证据，只核本次实际受影响的交界，不重复历史整套。

LP-01 本地证据口径：候选 `b5dd2963d6b392721febd27be6e246cd66d562a2`，基线
`d01aad7a5ebbe6aef1278d27b5174694cfcc11e6`。5 项定向由前端同次重放证明 1 项、
Refine 跨边／额外动作拒绝 1 项、CLI 正例／移后读取／单根邻接回归 3 项组成。两种 CLI
入口都按完整输出核对四种实际边：

- 保留 × 正常落尾、保留 × `continue`：本轮回调借用先结束，边上仅析构本轮 `item` 一次，再析构 `peer`。
- 转移 × 正常落尾、转移 × `continue`：`item` 仅由 `sink` 析构；边上仅析构本轮 `peer`，不补析构已移动的 `item`。

N09 的重叠实现已由 #917 独立合入；以下历史回归不作为 N09 的验收证据。

已核销边界：#911 / #914 的 R-loop Guide 规则与 SPEC-1022 有界原生 lowering 已合入；范围外的形状不随之开启。

**LP-01 三根同轮，#969 已合入（6202aa37）；以下为历史本地验收。** 固定基线 `77e3a1bc`，候选 `98bbe97f`
（tree `31649262`）专属新鲜构建 **8/8**（前端 4、SSA 2、双入口原生 2）。覆盖真实同轮
三根的保留/转移、自然落尾/continue（精确 i == 3 保留、i == 2 转移变体）；保留路径按 younger → carrier → older 清理，转移项仅由
sink 析构；旧两根对照仍通过。旧 `i >= 3` 仍待核销，outer-live 窄片独立本地 `1c11614f` 13/13（见增量账本）及 workspace check/strict Clippy 已通过，但不是 main 交付；不覆盖任意多根、
跨轮或 Project 实际 lowering 路由。外层 owner + fresh carrier + break 组合在 `50d81a3a` 正例失败、消费后复用负控通过；`0c0dc1b2` 已实际定位 break/header/自然出口同一 owner 的四项事实，当时仍有 deferred 且未发布 plan。后继 `4c8710b6` 已实际发布生产 Break receipt、核对原始代际退役，并通过原 break 正例/错误消费对照双入口和旧 Continue 邻控；仅一 invariant outer + 一 fresh carrier 有界切片，本地核销待交付，不开放一般跨轮生成或 peer/return 组合。参阅 [2026-12-23 本地证据增量](../refine-extended/coverage-checklist.md#2026-12-23-本地证据增量尚非-main-交付)：同一张增量账本记录 CF-01、LP-01、CB-01 最新候选、实际验证与余项，不在两页重复累计证据。

每项记录负责人、原样输入或选择器、候选 SHA、实际入口、正反断言和证据。区分待开发、本地已测、PR 未合、已合入、默认未启用；未运行、失败和跳过不算核销。

### 2026-12-27 22:43 SGT · 独立后继批实际证据（未推送）

基于 #999 已推送 head `5e92902e36835e58aa89c171416026805798b07a`、官方 main `6669b4dde0e37ebbe48917d18a278c57de62f101`。合批 `e99122d3` 文档门禁因四旧编号链接失败（SHA-256 `5ee71d2ce136d6420f1c5e15bbf4b687916f06f9ca58d7f1ea78163cd2a44405`）；仅修链接的 `d01f107c` 实际文档2811 PASS（`4c39774cc8c74625536e5eb83ecf4d0eafaa4416881fdfd8fe650540f1a2278c`）、行数 PASS（`dfbc7173b277e502936e2199e0ed08d699537ad9d246de8e183c5e37be48339d`），后在 all-target 检查报 BR-X01 测试 E0521（`ece20ecd48167d8b3e9c4548a83e7b66867aa1b2d73b69e834e9fc9888af88eb`），未执行测试。只修测试源捕获生命周期的 `c49c69a573254318eb104c44c17aaa6ceaa2b97c`（tree `c4a5a463e4d4a7736619f255620c7f31afd4c86b`）实际 all-target check PASS（`4521fc735b255b12f06ee228c7bc30f9d104caa60c310a85196515616606d150`）、fmt/diff PASS、编译 FE/CG/CLI（`a9672eeb8bf3333a7eee808ff6b690cf5aaa306e6071b4c23dcb818b5b98d17f`、`05e984934a4b9f3a0e9623b43a658cb3eb1cf0419073f74311cbd08f8c42b218`、`c30605cf4beff9f2de05fa3fd7356e0f53e01dbc76d0c7fb032957903c89b181`）。下表均归该候选，先 FE4/4、CG13/13，外部构建占用前停于首个 CLI，后续同一实际二进制续跑。

| 定向分母 | 日志 SHA-256（按 selector） |
| --- | --- |
| FE · 游标2/2 | `cursor_rebind_call_retains_actual_source_and_all_return_field_origins` `787333baf20271459c4fcd18c451aed61ac1d33b3bb4c6e713520bdb42edd6c2`；`cursor_rebind_call_keeps_existing_root_and_noncontinuation_diagnostics` `5533b19bfce8d971e2709c5d361148998e8347bd0849c133e860505ba98aa43f` |
| FE · retained Map普通凭据2/2 | `ordinary_validated_retained_map_receipt_uses_actual_unit_rows` `2ee485b0404bb65e0f549f984058676449de5b06143ed27bc694ba5772e9669d`；`ordinary_retained_map_publication_rejects_ambiguous_and_missing_actual_rows` `7374b6e40420b3a49720ccbef5be540edcb95f17b3d328ddb44120bb1169ef55` |
| CG · 游标8/8 | `real_return_rows_refuse_missing_duplicate_or_wrong_operand` `104869e926714f66a487dfd8682bdf76ee0802c2e72be056fff198f7a7dfefe1`；`static_field_return_can_rebase_while_the_old_cursor_is_live` `f7ca723819c28cf44ef31d505cb48663a3bfc2cb54864b2092fac2801ebb017f`；`field_return_does_not_authorize_the_wrong_actual_source_or_root` `cabac2e5426321f059c250b2e8dddf73f9b335d3e6927a3dfaf90d7dfc27b4b0`；`every_callee_return_path_must_be_a_field_not_a_forwarded_call` `64511c6e3b95b0b73c2db49f383f5d32c9b0804008322d5cbb7a3c60fc31f145`；`a_nullable_return_path_cannot_be_silently_ignored` `861d08a27f890a146c69e5d1c529ca0311b4969e65797d813087a4748a9e4fd8`；`rebase_field_call_must_not_end_its_source_before_the_child` `7b851e919dc472b114a5a72559035f1b8f31b8a397085863ec9f6e145afd184b`；`source_cursor_rebind_reaches_real_ordinary_callee_and_rebase` `49726247acdfee41d88e2f12e1d89e67785a02b9bfa1bcb38c93436f2b899e1b`；`only_owned_storage_projections_may_be_rebased` `f315c35733458e725419a5fbc142608a9dc78f35e84bfeaf95cec93bc33a6569` |
| CG · retained Map计划与物理3/3 | `retained_map_choice_freezes_exact_two_arms_without_a_single_runtime_origin` `18acba3ff361d3e2d17ce7321185dc438bfff975408c41963fb85ef236d3f324`；`retained_map_choice_does_not_reserve_tokens_for_unsealed_guard` `6a97d13ebd518191e6b74619cff9cc3e027ee4c5089808c5e36be0c0b18345f1`；`original_prebound_map_choice_authenticates_three_physical_calls_per_arm` `0a7d93798549ed330870bc7554d3d966a3ccd6dc3ae6f625353e2f20b308365a` |
| CG · BR-X01/02物理2/2 | `three_field_projected_child_records_actual_first_gate` `07c6767be10047ec7d7b8704a9ea27da6c9d4f5e4d1f608904cec94bdced50cf`；`ordinary_plain_alias_chain_and_cursor_record_actual_gate` `aa6a070d9bf79699ba332565e1498591c49f7043edb93789a74f64cd65d8c5de` |
| 公开入口 · 游标5/5 | `original_borrow_call_rebind_is_supported` `7ed9a718f039dd2bc76052a4dab1d55f958147a03730dda8926d812110ecf1b5`；`borrow_call_rebind_walks_owned_and_borrow_roots` `a5f2c29dba08c7a8f326921a2c421b0c71c80e0cc6a7e7401c28f0e85919f57e`；`borrow_call_rebind_does_not_admit_other_call_sources` `e9e13973cc70ace150d78d991a9edf45018e86e40f09f649c4ea2a46d6e80c3b`；`borrow_call_rebind_different_root_keeps_l0162` `cea9b7befe4d15d3f327ae6a2a28fe59c12ff126cea13d796576e3af4b5de7f4`；`sources_that_cannot_be_rebased_are_rejected_without_output` `edd75cf15fc9ca13e12a5205d3aec72a655167a225ec78db7525c2558009c369` |
| 公开入口 · retained Map4/4 | `prebound_map_callback_choice_is_lent_on_hits_and_misses` `0a68912c097123e45aa3a4fc5f0e81e4d1531eb01993741033e0123fa0a6aab9`；`reversed_prebound_map_callback_choice_preserves_original_root_tail` `1b7a789d550729e3670ba98bd318613e04201d48bf6f9df223c01560abc3d0a5`；`renamed_prebound_map_callback_choice_preserves_original_output` `68541ffac2e472713e84422023181ac7749898ef07a6ec4c9ffa15a848cdbbe7`；`prebound_map_callback_choice_keeps_capture_live_across_a_miss` `d86b3e87d1c393d7ee7afb6c816399242e416369c10e74a2a36b1e77614345a7` |
| 公开入口 · BR-X01/02正负4/4 | `three_field_projected_map_child_ordinary_entries` `3a8b748cfd9ed20fbf51170fbc7fef2dc5294bf98326281196ec87dc6fbcd771`；`three_field_projected_map_child_keeps_outer_root_frozen` `c4973f0ac21cd0f116cc151aca56c7f84dbafab00bb4abe45f42ce2191f0185b`；`plain_borrow_val_chain_coexists_with_direct_cursor` `b3aef5655ff941fcc60a7667a468b59b62bc64ca8e18116bbc1071466c9392c9`；`plain_borrow_val_child_keeps_root_frozen_before_cursor` `e95839227cd979085cf562301b640121528c1edbf7791ecb63551600c55df24d` |
| 真实 Project2/2 | `borrow_call_cursor_walks_actual_source_qualified_callees` `9f0b4f6ddf94715e7a325b16c7e626b1175542f9647c747edee305b0be54ca48`；`prebound_map_choice_observes_actual_visit_and_thunks` `7d9e510391f79e8cc1ba2e6d9150a35f2f1d1750f6cfec5eee70bd68a1eece9b` |
| 残余 raw 定向4/4（诊断非支持） | `rcb02_observes_active_payload_local_and_unrepresented_retained_subject` `659613e10142cdb49a4c52b24ee79437dcd5abfbe9fa67d61be63452f94bbf41`；`rcb03_observes_same_layout_owned_captures_and_unrepresented_other_root` `16423f25d953e9e3d32dbdde6d00f8cc70bbb6548569d0293cac0d6326582239`；`residual_guarded_siblings_report_actual_source_and_owner_boundaries` `47b53a810092076fdf01ad427059597dd181f9f5491334ef449b9cc1a819bd49`；`lp01_two_outer_residual_common_tail_observes_actual_root_loans_and_ends` `1346e408a0f76b796ae8e80578adcda5b7fcf49546d886b036fefa7c53d72c34` |
| 残余 RCB02/03 负控2/2 | `active_result_closure_take_keeps_moved_and_borrowed_subject_diagnostics` `ea0bba8ab4790b837be2276b0d2db8100744bd3eb8e29dca261c0fbece15439b`；`conditional_result_closure_choice_does_not_restore_either_maybe_moved_root` `be4cf2e3a3d0ba1a9566fbf510aa0ef170ba47b8e85ad9350491b964003a3d65` |
| 残余未通过3项，均真实执行 | `owned_box_capture_projection_actual_route_and_retirement` `7be9bafa9b1c9a512bac7884d00f56b1dc83fa153397227965187f9179a12e3a`；`owned_box_capture_rejects_moved_root_and_mutation` `159f5b3e451188094df37d0d0975cb0487583db4344d18c796af1cd541e7122c`；`generic_own_identity_returns_the_same_concrete_closure_once` `7239438ce3380248d7edb4d9f6cfa2d25e894f40a881ba0e18baa5216570f8e2` |

公开入口13/13、真实 Project 2/2（4 次程序观察：游标6 emitted Refine，object21144B→executable35672B，stdout106B；Map 原样/rename/reverse 各5 emitted Refine，object25624B→executable35400B、stdout96B；皆真实同对象、exit0、精确输出），合计15/15，独立实体21 Refine/0 Compatibility/0 未分类，非全局 D10 普查。现编号 SPEC-1491/1492/1493 仍须交付前复查；BR-X01 仅三字段固定切片。RCB04 实际两布局 MissingFact（`b.value.x`），该负控夹具先报 L0084（非目标 L0131）；RCB05 原式双入口 L0140 是 Guide07 无法推断时的正确拒绝，显式类型与已确定具体泛型实例两个合法控制尚待实际核验，不登记生产缺陷。真实第一门禁及未运行项详见 [残余清单](residual-composition-checklist.md)，不将诊断成功算能力已支持。

### 2026-12-28 SGT 本地 LP-X03、LP-X04 与 BR-X02 定向证据

本段追加至既有账本，不替换历史分母。三次均以官方基线 `5fb316e3d810f155a04054ea477a67159670fd36` 为祖先；仅 Mac 串行定向运行，无远端交付、全量 workspace/Clippy 或双平台通过主张。原始日志保留在本地 evidence，不提交重复日志。以下 SHA-256 已逐一复核实际 stdout/stderr 与结果记录。

**LP-X03 双入口正负与 hosted 邻控**：`6166dee661a5dcf431f326beb6e16e061a7c5364` / tree `00cae841e5cd85489c6eb892adaac3dedebe58b3`，证据目录名 `e23-6166dee661a5-actual-20261228-115828`。

identity.json `599886b81fe528d0c6be31178d0ae4811d3ba0608048e918611c86b557d2ab63`；results.json `12d798838dfe50c0421cb20252363fd68d92e336d39267a23eb12e47f1fdcf8e`；编译产物记录 `a864a21adfd23f96e9895c8256190fbaf235f0dcfd2952664ea557e6ae9038ac`。

产物记录中的 SHA-256：`project_cli`（test）`16ea86c1758b31e5d71273b80637fa99febe90d78cd3e2c3d8e239b561146cf3`；`kovenc`（binary）`da181986c818b5778ad135b2b605282323672e9456d284b938be4888267e1744`；`kovenc`（test）`b727c6dd7081c793613d85124101f654747bc0141cfdeb552fd5790513400511`。

| 实际执行项 | 状态 | stdout SHA-256 | stderr SHA-256 |
| --- | --- | --- | --- |
| `03-cli-compile` | PASS | `b8419a9c76f646b4f194a25bf2effc5461fb8385c06531b6f5b24d0985ce36a4` | `7ba28eeed9a29f43f5a79a443761970dc05f8614a40e076f5736c7600288af1f` |
| `list-kovenc` | PASS | `b677f16861e4a068db5c4f3d60566e8cdd593414d6f3e8d56e8549e31823bde8` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `hosted_three_same_round_alternate_receipt_does_not_import_private_list_hop` | PASS | `9e5e2a26c21c764fa286453cc2520e8c419f8cb44356c70febb47db8f640ef4a` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `hosted_alternate_same_caller_private_fold_is_not_newly_admitted` | FAIL | `d8b5246c693c2df31c483870c2fb53444c0364b214e95e603a50dda1d0fe6682` | `4a1fda84d0041d335b16e0375be4b1b5dafa6e6dbcca8360b886658e72c8bf6b` |
| `list-project-cli` | PASS | `b5653348843968fb3bd496ef25cf54f24e789201d20816ce2bd83cefa3e97c98` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `mixed_loop_same_round_three_roots_break_return_cleanup_order` | PASS | `6b7117688ba168bf4a30e00fc22ef5ac2516f0bffde924473dfed9cc28d5c491` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `mixed_loop_same_round_three_roots_alternate_exit_rejects_moved_owner` | PASS | `cddf91c54d08b89a76bb7c8046f260ec798bdf02490b828e06e5b24ed141bff6` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |

**LP-X03 hosted 修正、LP-X04 实际首门禁**：`37806e0cd73003c0c553bd2ebf94096e8de17b34` / tree `cb49db24ff81da56d6168661ee0cfd0ba1f4d501`，证据目录名 `e23-37806e0cd730-actual-20261228-120404`。

identity.json `75c1260e691640119c78e388064b5d3e981eb84cd67d5d4715000a2c3efb1655`；results.json `8d78992b6776c6507a87ec8989e427dd88e655ec4e12c6a0fdd1b8c2b0ea0b29`；编译产物记录 `80bd972568de7b6ced236ec34d760d60ba6eb8ae901209480881d796774210bc`。

产物记录中的 SHA-256：`kovenc`（test）`bf25e4da229efb2f6268c2ef6b439dfda8840cb37a1295b0070f2657dc48e9ce`。

| 实际执行项 | 状态 | stdout SHA-256 | stderr SHA-256 |
| --- | --- | --- | --- |
| `03-cli-compile` | PASS | `fe89870394d5b15239dc57aee981c3a1ba985e901ed6f1ed55a747d4ce400fbe` | `3c72385067fa8154706d498a7f5d8479a9f53164cfe6e36979519a66a2052692` |
| `list-kovenc` | PASS | `84db5071add611b6d85c5384a1c503f9d9d85f75cb0e181aaca178ed8e3703f8` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `hosted_alternate_same_caller_private_fold_is_not_newly_admitted` | PASS | `9006a6129f526a164522011d482ec304dc5e01f5e4d19abdac6732512479455e` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `frozen_project_routes::lp_x04::lp_x04_original_outer_and_two_fresh_continue_actual_entries` | OBSERVED | `171d993bbf758ef27f139f0ec58e82b27c2679d11011fefa55522213e2603b10` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |

**BR-X02 真实 Project 同对象**：`2c209f02f4dec089f9c8460a3fcb8d683f678d80` / tree `eb78be77c11d6b1df6d54e9196dc3898444d5da9`，证据目录名 `e23-2c209f02f4de-actual-20261228-121232`。

identity.json `db2cd5dda9b62601763c34957b1bb7a8dcc263b2e6d617dcc9fa608a3be63e72`；results.json `65e4a89abeabe270f11e47163ff039f680b87b4b2f5b94350e3041c9a53a59cf`；编译产物记录 `c0c5b2d853df063e19d56fb366d0401c8f91ddc88060cd5480c29b3263b9c315`。

产物记录中的 SHA-256：`kovenc`（test）`f35f74423519a1bd5bb10d64963f8ec2f45b6d2dc59ec5c1252e90ed1c1f3932`。

| 实际执行项 | 状态 | stdout SHA-256 | stderr SHA-256 |
| --- | --- | --- | --- |
| `03-cli-compile` | PASS | `63f5a8814cb10f403be7c3bef0550bbe205274cb7c8def1faa04597002befbbd` | `1cbd087c1c6a6518b6134dbc9c2e69a7661ade729f558fe3b922a5218ead5666` |
| `list-kovenc` | PASS | `5b46532c05f3e1f2bd5399a811b0727fe08af24e8f590468032b7f7ef2d5bb43` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `frozen_project_routes::plain_lexical_cursor::plain_lexical_cursor_observes_actual_project_entry_and_owned_consumer` | PASS | `f138c765258d58331b59fbc08878e70f1536f339d7a9503f0a536860d711269b` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |

**核销边界与实际结果**

- LP-X03：6166 实际三个 selector 通过、一个失败（3/4），不是全绿。两类普通公开 selector 分别覆盖原样三同轮 owner 的 retained/moved 受控 Break/Return，Single/Project 逐条精确输出及已移动根 L0131/source span；旧 Continue 路径不重复记入。独立 hosted 私有 List hop 邻控通过，同 caller Fold 邻控原使用 `println(sum)` 在 validated typed product 前失败，未进入目标拒绝检查。37806 只修正该夹具为 `println("${sum}")`（保留同一真实 Fold 调用），两布局 Break/Return 的 hosted selector 通过；前一批 3/4 仍保留，不写作同一 SHA 的 4/4。仅此有界同轮三根与退出，不意味着一般跨代多根、任意 CFG 或私有 Fold admission 已闭合。
- LP-X04：37806 原 `lp01_three_same_round_roots.ko` SHA-256 `ae0990dac15ce217f22673764aa233075a1bf6955101ce2edc8d0fee50dcb6c4`；将其中 older 移到 preheader、退出后才 show、保留 Continue，实际单文件 SHA-256 `67588d5f884987d4b773665fa09e19d197269ff5f5509ed9d25b3d80f7bf8360`，Project 源 `adf18743c59a82912a62a93ca8d8a8bac293619308f6e0ac9a7192c848f9a106`。两入口 check=2，Single build=2、Project build=1，均 deferred codegen facts、无产物；未执行原生、未取得路由。检测器状态 OBSERVED 而非能力 PASS。用户已批准该窄形态后续实现；当前未实际构建或认证其修复，不授权一般 carry replacement。
- BR-X02：2c209 的同对象观察器 1/1（前一尝试 1d5b 观察器编译失败，未执行；不得把两次都算 PASS）。既有原始 521 B 源 `2bd9bd84721631153d8755295d791d779e09be2f001bddffd665023c5670936f`，Project 带 package 源 `3ba0d21c15732cddadde72c0bcc7deb071fc5b97cfeb0f582b3eb27aa321a5c7`，golden 15 B SHA-256 `5edd79e0271b871e24cfd411723996e64f1426187bd906f1cd9bd659760fb40a`。真实 Basic admission；Unit17 SourceId0、`consume` item3 span135..193、`main` item8 span194..532 两个均 Refine；实际 main→consume DirectCall instruction58、block3、span517..530，非从名称/输出猜测。实际同一 object 11752 B → executable 35432 B，exit0/精确 stdout15 B/空 stderr，2 Refine、0 Compatibility、0 未分类；此前普通两布局 CG 与公开双入口正负证据见残余清单，不重复计数。SPEC-1493 的历史 nullable 原形、其他游标来源仍未验收；保持 active，待合批正式门禁。
- 本段不更新 CF/RCB 独立未核销项；其各自当前候选审核和实测仍在跟进，未以 LP/BR 证据核销。不将本地路线观察或 detector 成功计入全局 D10 路由分母，不宣称 SPEC-0341 已退役。


### 2026-12-28 CF-X02 四源窄切片实际证据

**本地定向候选，未推送／未合入。** 用户 2026-12-27 22:59 SGT 批准五组窄合同中的 CF-X02，沿 [SPEC-1446](../../docs/specs/active/1446-cf-guarded-complementary-resource.md) 的既有双列基础另做 exact 四生产用户源、四个同作用域原始根 A/P/B/C（first/sentinel/second/third）、三个 distinct sibling direct-own sink；不是任意多根或新语言语义。原外层 true 进入内层两真实分支，false 唯一新增直接移交 C；无其他提前退出、重绑、活借用、额外源或可变 ABI。

#### 固定输入、构建与证据身份

- 同一原 [Project fixture](../../crates/lang-cli/tests/project_cli/complementary_resource_project.rs)，由原 guarded caller 仅增加 third 绑定和 `else { sinkThird(third) }`、第三个独立 sibling 源。实际测试使用该源码（不是合成 SSA 输入）。重建核对 caller 508 B SHA-256 `033af1cd0263423d93d43f6977652cd0761b74b7a488d21c90431a06b7485339`；First 63 B `2b9aed0c5e8174c8365a25a2e79b9e3bb5c5365490f8e3a0a8f5f766bab69dfb`；Second 65 B `29230149c3260f3f0ae113ad5e00c0fcea645cbecbd8ddfc534361ebc778cb18`；Third 63 B `5cd5b477ab5db03693cc788f00d0fdc22d4f6206052d071c17558c54cfc59fab`。四组合原黄金 stdout 177 B（期望文本 SHA-256 `71590a8d0c859bb015655d8767c52229ca6096fadabfdbd24105b7cedf60b55b`；实际 native 正例断言逐字节相等）。
- 首批 a5 `a5fb85fc0607484b6136b2c1f87b3bf18d597760` / tree `0dc7c55aae19ccf6d335638ff21d8a92fa2ccec1`，基线 `5fb316e3d810f155a04054ea477a67159670fd36`；实际 Mac FE/CG/CLI 编译及独立 selector 列表 PASS。evidence ID `e23-a5fb85fc0607-actual-20261228-122110`，identity.json SHA-256 `190b20e2be2bf6ad5bd61eb47bb1b5ceeebde31e067f72164cf2885b07b81bb3`，results.json `281003890f52cfcf91721a9b285a9959c637da00ecf6b63768bd6b2e85c4cf97`。实际 9 个不同 selector 中 8 PASS、1 FAIL；未把编译/list 或邻控冒充新能力正例。
- 后继 7e `7e0591fa08871b74d4dfbd8693550406991b349d` / tree `a8f12b69a3c96c05e2b6e07b0de0714efbaf92e5`，直接父 a5；唯一差异一个 `cfg(test)` 物理 oracle，比对三个最终 nullable PHI 参数精确实体（之前错误递归追到 Wrap/Null 多 producer 后要求单一原参数），普通 sentinel 仍严格原 producer，保持 exact source/顺序/负控；没有生产变更。evidence ID `e23-7e0591fa0887-actual-20261228-122650`，identity.json SHA-256 `f5b8e49d48d9eac94068f8c66685b3de4ba21adb6ed5c2b098000a1e7c30586f`，results.json `cbdb7b70ee50d6ff4b5b346a126afb6c09c5ac277c99d84e8be868d69824daa8`。仅重新编译 CG、重跑受影响原 selector **1/1 PASS**，两源注册顺序均实际通过；不是另一次 9/9，也不重复计先前 8 次。
- 证据归档时重新计算 a5 全部 16 个结果的 stdout/stderr SHA 与 7e 3 个结果的 stdout/stderr SHA，均同 results.json；a5 FE 测试二进制 `66612c365e6dc2f27995028da1738cc7ee272588f958e496e76e874608ff94a3`、CG `97d9595e4f295edbd55a52b80c09ae7550330c2a0271630b28fc0ac5def500a7`、CLI 测试 host/kovenc `f43aa9d2b36f8da02fa1f59819a353dcc68ac0d9bef3fe87af67e41240b741b8`、project_cli `2ff1407baebc416e013dc0f59c4c7c20e859978140595349df8419ad4c3d4431`、实际 kovenc `9f1f1bc7740140b4f18c5cb96dae6517780dcc68905d8624068c7d050b7fe966`，以及 7e CG `1388cbf0426ccbe7f94a09647cba66952b4f257d4e64a548f18a4d7450765ae9` 均与各自 artifacts.json 的 SHA-256 对账（不在文档中重构二进制路径）。

| 实际 selector（每项唯一、实际执行） | 候选、状态、stdout SHA-256 |
| --- | --- |
| FE `third_guarded_sibling_joint_actual_planner_proof` | a5 PASS `ab4366cce9089a337ebe3e2568af074121ffb0818e6e12b4bba0e82f68fdd9fe` |
| FE 邻控 `guarded_complementary_split_sinks_report_actual_raw_owner_joins` | a5 PASS `11c4a3e4aa2dcfae7cf2cec4494ce92fd4fd2fa4f571c813d67aafd63a9ba3f5` |
| CG `guarded_third_birth_rejects_same_type_literal_and_payload_substitution` | a5 PASS `a927b29167c0f02298a098995fe11f2bbf636e2a0e4801ba3fa7c26a3262f51c` |
| CG `third_move_and_checked_predecessors_reject_identity_polarity_and_retirement_errors` | a5 PASS `b055d3a1e27d4930f0644e7166af7f1eeea025ad9b1ec342cd05d89515a9f487` |
| CG `third_guarded_complementary_requires_actual_refine_ssa_llvm_and_order` | a5 FAIL `d4c3bc8e22383fc491faeac4f571626958d10a7570b65d8683949f8f1f496341`，stderr `03cc2261d1e3694fb69e8528ef780eb378cee584909822e2d1f963defe302ca9`；7e PASS `bca92d0a6d147703b64572b8a9e0814a34b9e9c9d18daf7f89cdfcc72e19339f` |
| CG 邻控 `original_guarded_complementary_split_uses_exact_two_level_refine_and_cleanup` | a5 PASS `93a6ffffa356615bb71e8968c7f948b9348e3b63b3a3dfa86915c4164c1408ed` |
| CG 邻控 `guarded_explicit_false_arms_use_actual_scoped_refine_and_lexical_cleanup` | a5 PASS `3836ec7f8ea2fd5bf283d0019eba30b9c9e3ff70401b96796130a667b839e131` |
| CLI host + opt-in 同一对象 `third_guarded_sibling_host_accepts_only_exact_four_production_sources` | a5 PASS `8dd585780f380d6ef25a4049d8ef761ae35dc3038ee776a5826e7405accdc080` |
| CLI 原生正负 `cf_x02_three_distinct_sibling_sinks_and_sentinel_require_native_project` | a5 PASS `227171e2019b632ec58aa7c4f578e4296517d70cacbf29624475febcb7a850ad` |

上述 PASS 项 stderr 均为空（SHA-256 `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855`）。编译及列表另计，不作为功能测试分母。

#### 实际联合凭据、物理与宿主结果

- a5 同一次实际 Watch 认证 A/P/B/C，三条真实 Move（e20/e23/e27，三个不同 sibling source）、原两个实际 ResourceLifetime e24/e28 marker 及 `CallReturn(e31)` 的 temporary e30（378..384）先于真实 sentinel `ControlTransfer(e32)`（162..170）。最终 published receipt 仅确切第三列附加；原 marker 不手工清除，原 raw sentinel 不补造其他 named Drop。实际缺 parsed registry、重复 claimant、same sibling、wrong root 均无 joint receipt；缺 construction key 和同类型错 descriptor 负控、实际 marker/row/source/target/顺序突变等均严格拒绝，旧双列不扩大。
- 7e 真正四原始根／两个嵌套 guard／七物理块原因果：inner 两个真实臂分别转移 A 或 B，两个条件列实际 Wrap/Null；C 在两 inner 边均存活，outer false 精确移交 C、该路径 C 为 Null，outer true Wrap 原 C，按真实双前驱运输三 final columns；literal output 六操作完成后四个 Drop 严格源和 rank，唯一个实际裸 return。SSA verifier 与 LLVM 均通过。两种源注册顺序（caller SourceId0/SourceId3）实际 final 日志均如下：

| 词法逆序 | 实际函数1 instruction | 实际 Value index | 认证来源 |
| --- | --- | --- | --- |
| C | 31 | 21（exact final PHI） | return 390..396 |
| B | 32 | 23（exact final PHI） | return 390..396 |
| P | 33 | 20（原始 ordinary producer 29 的合法运输） | sentinel 声明 162..170 |
| A | 34 | 22（exact final PHI） | return 390..396 |

  两布局每行 `matches=true`；真实已发射 SSA 的同类型 wrong literal、wrong direct target、C/B final Drop 交换拒绝保留；纯物理独立 birth/retirement 变异另有 a5 PASS。这里的 SSA ID 是本次日志而非生产常量。

- a5 特性观察打开：同批 `list-kovenc` 含 `frozen_project_routes` feature-only 测试（stdout SHA-256 `c9697e059dec64219cc511b3c3f4b53c2ffac65d6cb6a0b9a5dcc9c0a92c1372`），因此该 host selector 的 feature block 实际执行。真实普通 Project 四 distinct rooted production SourceId/SourceUnitId、四源码精确 bytes、同 emit_resolved/同实际 emitted object/link/发布 artifact 及运行前后文件身份与 bytes 核验通过；`work` 的真实 non-synthetic ordinary source 必须来自该入口源、exact authored span，4 个不同真实入口 DirectCall 指令与四个原调用跨度，以及 3 distinct sink 源/物理 ID 和对应唯一实际 arm call 均源限定；`work` 实际 Refine。不是 stdout 反推路由。原 solo app.main observer 仍只认证一个源；四源是独立 opt-in host 测试。重复／缺失／额外第五根、错误入口／源码 bytes／embedded standard 冒替拒绝。未从日志额外统计 object 大小或全模块路由分母（未打印这些数值）。
- a5 mandatory 普通 Project check/build 均 exit0/空 stdout/stderr；同一实际 native artifact exit0、stderr 空、原四组合逐字节 177 B 输出，三个 maybe-moved 根逐个 L0131（check/build 精确 primary 源和字节范围、无产物或临时文件）。实际 false 两次 C 由 sink 释放、join 后 B→P→A；true/false B 由 sink 释放、join 后 C→P→A；true/true A 由 sink 释放、join 后 C→B→P。Single/Disabled、普通双源/三源能力不授此四源 lane；不把四文件组合写成单文件已支持。

本条仅本地窄形态定向实际核销；其余跨源 factory／early return／Result ?／任意 CFG、一般资源数、D10 全局 route/Compatibility 退役、Guide、跨平台 CI 和正式合入证据均独立，尚未因本条完成。


### 2026-12-28 LP-X04 批准的单 invariant 与双 fresh Continue 证据

**仅本地窄定向候选，未推送／未合入。** 用户批准 LP-X04 的一个具体组合：在原 `lp01_three_same_round_roots.ko` 中将 `older` 移至 while preheader，保持原 `item` 条件 move/非逃逸 callback、`peer` 同轮 fresh、受控 Continue，将 `i >= 3` 换成原实际写法 `i == 3`，循环结束后词法 `show(older)`。共享 outside 参数仍是 Borrow，不是第三个同轮 owner。该组合仅认证一 invariant 原 generation + 当轮恰二根；不授权 mutable carry replacement、多代、此组合的 Break/Return、一般跨源 CFG、ABI 或 Guide 变化。

此前 [2026-12-28 残余初测](residual-composition-checklist.md) 的 37806 原样 Single/Project check=2、build=2/1，deferred、无可执行物，属 OBSERVED 失败而非支持。原源 SHA-256 `ae0990dac15ce217f22673764aa233075a1bf6955101ce2edc8d0fee50dcb6c4`；上述四处精确变更的 Single 761 B SHA-256 `67588d5f884987d4b773665fa09e19d197269ff5f5509ed9d25b3d80f7bf8360`、Project 加原 package header 后 773 B SHA-256 `adf18743c59a82912a62a93ca8d8a8bac293619308f6e0ac9a7192c848f9a106`；原样黄金 stdout 185 B（期望文本 SHA-256 `25784d7c59d762eda02ebc1ad96dbb21f4ddc2c0809cceb23277729aa98c77b4`，实际原生输出逐字节断言相等）。

#### 实际候选与证据摘要

三次全部以官方基线 `5fb316e3d810f155a04054ea477a67159670fd36` 为祖先，Mac 串行执行；归档时全部实际日志、identity/results、各 artifact manifest 及现存 12 个独立二进制重新核对 SHA-256（全部一致）。

- 80c `80c237052cd8b0730ba9a6610dda1bf63238059d` / tree `01984c905b9b004c2a349ccc050a1ccc2db79331`；evidence ID `e23-80c237052cd8-actual-20261228-123135`；identity.json SHA-256 `e5bbe68e7abd1ce6ab109bd34bdaa67333f01c1c590207197ad19628a5f8b50b`，results.json `2d8e7cc25f66074ddb457c4c299efdc363db55c47a6a58696d6fc3a60d68501b`（实际 17 个阶段/selector 结果的 stdout/stderr 全部复核匹配）。
  - `01-fe-compile.artifacts.json` SHA-256 `413301e3ed7de99e8de598de6860625d911b12a0a7c89e0db9efb23287d21a53`：lang_frontend（test）`aab14be658f990c0d7c6768fcc73682671d88634652800d601c34e02366cc25f`。
  - `02-cg-compile.artifacts.json` SHA-256 `f320a6e5de365d80898317e9de29bdbdfe09672be86fb4400151f082643b6f51`：lang_codegen（test）`4bcc8550b81103421705b6116b22ed7adb5d2db4ede61e0c39a245d63d46c6e3`。
  - `03-cli-compile.artifacts.json` SHA-256 `36747dbab89a4ae3d35dd54d6bd63e974cd2f5aee119013b0537944b8cf1e068`：project_cli（test）`138dd65c7fb4a401bf3fd41af3f4450de16ed4300e678a7e1e59c00af41fa5dd`；kovenc（binary）`8faafcf161c7886034db0024376765723119fedd71bc96ab14eb834331dc2ae6`；kovenc（test）`37a80ae454c8071fd22a79f2124c50c550f2096653b0393b9dc484b293e0682e`。
- 3f61 `3f61ed9d7dd138fa0cbaaa24d1a04c49424ad7d9` / tree `e0cb1e608f7bab5174c8a296d0b2ca226bae15ac`；evidence ID `e23-3f61ed9d7dd1-actual-20261228-124019`；identity.json SHA-256 `af6a6654f10d0f8aa4cfed2bce042796299af7a8b49d3178f911b8f60e168833`，results.json `22bc7253f4949d672596d2725af39e497bd16a8fc7d439365b7079cb31430ff8`（实际 13 个阶段/selector 结果的 stdout/stderr 全部复核匹配）。
  - `01-fe-compile.artifacts.json` SHA-256 `7706a10a2da63ada15a1203e8039782bd69c7522cc8f1884d5a6683bd3a70a10`：lang_frontend（test）`dc1009eb6f18a0d0442ad5cb95126db40eead2a9bd9aa293ea7dcb9e3410ee15`。
  - `02-cg-compile.artifacts.json` SHA-256 `bf65e312640658b728440cb0acf9c6263ef8d3f8998921adcd5909077d497e9b`：lang_codegen（test）`d0fe8c90cb61e1fd124371ce8c76f12b2f7ec48bacd482967bf3bac7a6128b7a`。
  - `03-cli-compile.artifacts.json` SHA-256 `8895dc7495282749c3accfee4d4614f761595c62240c79b22644e4a2c0ede758`：kovenc（binary）`c1e8826d355cd1db4c4e9b38af731ad84ef0cc5d37be02167b27d3242463e4a6`；project_cli（test）`ffd24cbda2dcaa621f2ea7172042aa73cf04cdcbc85d939c87f818a99d2a8fff`；kovenc（test）`6b8e935803e5a18442e0de52e98ef7f690dea7dba71c891df406bfcbc2325355`。
- 218cd `218cd5f893dbe14eb05660503de656c64c80fa1d` / tree `58d4397c70d0fa3254a4b2705b2edb7753cbb2c9`；evidence ID `e23-218cd5f893db-actual-20261228-124733`；identity.json SHA-256 `d70886790f3d52c5f3f430308d3cdd18bd79ffbdd221e9b9eff0d5ecee513935`，results.json `04247e752a1d752943d7a4f0e0a1b90a882f13d5d442436bdf604a6310d60518`（实际 6 个阶段/selector 结果的 stdout/stderr 全部复核匹配）。
  - `01-fe-compile.artifacts.json` SHA-256 `a18a147ad30299f01b4c5a15be0c50066df1da82871bdddb27d96de84ca637a1`：lang_frontend（test）`c6902803d24a54f813e21ea86664bca78431518d1f1e9f9fa7e8ef20da266b74`。
  - `02-cli-compile.artifacts.json` SHA-256 `9881e311c80746a636395ae9b0fd274ba23028c342ef4acfbbee6a40e1a9e80f`：kovenc（test）`c1c0d1955f7536ac1d7941a8a89574fd8bd2ee02eeffdbe271be115da7a51557`。

| 候选 | 实际 selector/严格门禁 | 状态 | stdout SHA-256 | stderr SHA-256 |
| --- | --- | --- | --- | --- |
| 80c | `an_outer_owner_is_not_a_third_same_round_resource` | FAIL | `e68bb6919d622adc5ae4f0480ed4c83510e983809ff010b7ff8497ee4612097b` | `ba3052300317a19ef7af659ff65ca5fb150095b73c59c1ab940e32f3d9f739b2` |
| 80c | `lp_x04_rejects_wider_outer_roles_and_preserves_moved_root_diagnostic` | PASS | `ca2a32d2f8ba6fdf437db5352d7cb17aab79dd44b6d4fbe1523e82c630864b04` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| 80c | `mixed_loop_outer_local_and_borrowed_formal_keep_distinct_preheader_obligations` | PASS | `3fd006ff2d404991bf3d6ae527f2f382d39a62f6ed0d268dad88d6e46b260096` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| 80c | `peer_pair_seals_and_publishes_the_same_two_physical_exits` | PASS | `9c4f327be0133e4c1b43a665f4276fa33355fd5d3bf92e09fbd23658ba88a1ff` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| 80c | `original_three_same_round_threshold_seals_both_actual_exits` | PASS | `0b97c6936e6fa9b56dd95e54b7eddc2d11fbe6a8b2970cf6fcb19390e3fc6461` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| 80c | `lp_x04_one_invariant_two_fresh_emit_actual_continue_and_lexical_cleanup` | FAIL | `db8af67d2b22dcae57f96dd9e8cbcb8e55c1ed96473cac5645444c7056a51191` | `7467847340bbe2c1e3e53e02cf93731252bd959e16ff577bb9b647d37d9991da` |
| 80c | `lp_x03_three_same_round_roots_emit_actual_break_return_cleanup_edges` | PASS | `f3b7e5e3ae437f964d90605b7df3500da1ee805bc5328c35fb8b7f5b4ff1a1ca` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| 80c | `lp_x04_original_outer_and_two_fresh_continue_actual_entries` | FAIL | `f94bc72a2b5c9d1ed69de55c2a7da14699cc27843904821dfa6d3d217baba40f` | `1ee90f88fabc19fb49d8efbd34936d3bc794cde10d22d1e9ee5ad0ee42fb9611` |
| 80c | `lp_x04_invariant_peer_retirement_on_zero_one_two_and_moved_edge` | FAIL | `c9651aa5a0aa578e34e8366d077e3ecbb35cf836c693fa4a571e784e90bdc8b4` | `826c9a8284aa1db7c6a2a4b6b42c4d03f314b5bce81a5303db6335bbdcab73ea` |
| 80c | `99-workspace-clippy` | FAIL | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` | `1c5c99c9f891d8d713f38c2616e978ba1ef285b2602c173d1dd5251e562d0452` |
| 3f61 | `an_outer_owner_is_not_a_third_same_round_resource` | FAIL | `5250e21eee7e89ef8a6272d63a9d0c38147df3bc974dabe2c2aab6482565dd68` | `e99f8b32c7a7926efd4b964a0e47de03393143dc87be3086dad59e7fec57957c` |
| 3f61 | `lp_x04_rejects_wider_outer_roles_and_preserves_moved_root_diagnostic` | PASS | `ca2a32d2f8ba6fdf437db5352d7cb17aab79dd44b6d4fbe1523e82c630864b04` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| 3f61 | `lp_x04_one_invariant_two_fresh_emit_actual_continue_and_lexical_cleanup` | PASS | `cee75af7ebb7bc7cecc2e07f16a42b4dc5d5a317a89333cc4df359c1cef27244` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| 3f61 | `lp_x04_original_outer_and_two_fresh_continue_actual_entries` | FAIL | `f8730b8336f9751f3b7972c12c855895e28a081e47f42616290a1f77cef5f40c` | `7ac73ea2c86ebfa42025bc34ecf55cfdd5f9b817737db303c67da59326b8b634` |
| 3f61 | `lp_x04_invariant_peer_retirement_on_zero_one_two_and_moved_edge` | PASS | `f7d50bd247cfd9b47f7fcc5ffe3738f16a63b56c267c669560a3e9ec2417745a` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| 3f61 | `99-workspace-clippy` | PASS | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` | `5e3fbaa0f1ca1f87a7da43215fae041bc38071932c02ad5ed360984f86b35258` |
| 218cd | `an_outer_owner_is_not_a_third_same_round_resource` | PASS | `4afb0cd24e24e26579add58c740eacbee87e7828d2b52515f04401561290a18f` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| 218cd | `frozen_project_routes::lp_x04::lp_x04_original_outer_and_two_fresh_continue_actual_entries` | PASS | `6c1eddf0591b48c80bbcd6428b20bdc599dbca3439104b2b4956495444af3c82` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |

- 80c 实际编译 FE/CG/CLI 与列表通过，但 LP-X04 FE 正例、CG 缺 actual invariant-peer receipt、两入口原样（Single check/build=2/2）及 0/1/2/4 native selector 均真实失败；旧 FE 角色/邻控及 LP-X03 CG 仍 PASS。严格 workspace Clippy 实际失败于 `fresh_loop.rs` collapsible-if，保留失败。9 个定向 selector 5/9（旧邻控含在该分母），Clippy 另计。
- 直接后继 3f61 对原构造表达式使用已完成的真实 ownership construction-plan（一次每源索引、actual target/formation/argument delivery/HeapOwner/无 terminating operand），不拿普通 call_dispatch 假代构造证据，并修实际 Clippy。FE/CG/CLI 编译、列表与 workspace strict Clippy PASS。LP-X04 5 个实际 selector 中 3/5：严格物理 CG、0/1/2/4 与 moved-edge 双入口、角色拒绝 PASS；FE 原正例在 name-only 测试 helper `item` 非唯一（两个同名 symbol）处失败；同对象原样在实际 Refine emission 尚未记录 route（Unclassified, Unclassified）处失败，当时 Single check/build/native 和 Project check/build 已成功但未过同对象验收。未把这两个失败算成功。
- 218cd 直接父 3f61，改 FE test-only oracle 按确切 authored lexical scope/source 选择根及角色，保留原负控；另一改动仅在 `project-route-observation-test-support` feature 下记录既有已成功的 `emit_mixed_loop` 实际 Refine 完成，非变更 lowering 或公开语义。重新编译 FE 和 feature CLI、列表及两项受影响 selector **2/2 PASS**。因此 LP-X04 五个不同窄 selector 由 3f61 的三项实际 PASS + 218cd 两项补验支撑，不称同一 SHA 的 5/5，不重复计 80c 旧邻控或编译、列表、Clippy。最后同一集成树 workspace/双平台/CI 仍待门禁。

#### 联合 proof、物理和公开入口

- 218cd 原样 FE 真实 rooted/memory 两布局，在同一 source-qualified lexical scope 验证 `older` 原 preheader owner 保持至两个真实 backedge，new peer/carrier 实际各有该轮 formation、delivery、retirement points；明示非三根同轮 receipt，普通未授权 admission 不由 sealed lane 反向授予。原组合只准 Continue；Break/Return 角色仍不授该 compound receipt。3f61 实际负控 `var older`、额外循环内 outer borrow、重复循环外 outer borrow、已移交 item 的再次使用均不授该 compound，最后一项保留 L0131；非缺口形态不据此登记为语言非法。
- 3f61 真实 CG 两布局完成普通 prepared mixed-loop Refine、SSA verifier、LLVM：原 A=older 的唯一 preheader allocation 经 header 两真实 backedge 仍为同 owner，B=peer、C=item 和 nullable carrier 不跨轮。真实两 split predecessor 中转移 C 一次至 sink，empty nullable；保留边实际 callback invoke 在 wrap 前。guard condition/polarity、原 var take 反转、实际 i/header 及真实 increment 与 Continue、自然落尾各真实边对齐。两边真实年轻 B Drop 严格早于 C carrier Drop；转移 C 仅由 sink 释放，空 carrier 不重复析构。loop false exit 上实际 Shared loan rooted 在 A，`show(older)` 结束后 BorrowEnd，A 只在真实 lexical exit drop；无中途 outer drop。原真实 0、1、2（ moved generation 取 Continue）、4 轮变体的普通 Single 与拆分 Work/Main Project（共 8 个实际 run，退出成功、逐字节预期 stdout、stderr 空）均在 3f61 通过。
- 218cd 原样 Single 与单用户源 Project 均实际 check=0/build=0，空 stderr、实际 artifact exists、无临时输出；各自执行同一生成 artifact exit0，精确 185 B stdout。Project 实际 `PreparedMixedLoop` admission，同一次实际 object/链接/发布/运行的 bytes 和物理身份验证，七个 emitted functions Refine、0 Compatibility、0 未分类（仅该 Project，不是全局）。实际 Unit17 / SourceId0：`work` (module0 function4) item11、source token1、Declaration340、ordinary 源 272..698；`main` function5 item13、token0、Declaration341、699..772；唯一 main→work DirectCall 指令5 block0 源757..770。保留边实际 generated `PlannedThunk` function6，源 owner item11/token1/Declaration340，lambda e41 源517..531；work→thunk ClosureThunk 指令37 block5 同跨度。实际 work→sink DirectCall 指令33 block4 492..502；work→once 指令41 block5 512..532；work→show(older) 指令24 block3 665..676；thunk→show(item) 指令2 block0 519..529。源范围、实际 emit route、入口与具体生成函数来源均由同对象 receipt 独立验证，而非由 stdout 或名字反推。日志未另打印 object/executable 字节大小，故不捏造。

本证据仅当地窄定向验收；暂未合批发布或正式 CI，跨代 mutable carry、一般多根/回调或 CFG、其他入口/形式、D10 全局 Compatibility 退役及新 Guide/Spec 编号均独立，不在本页扩大或核销。


### 2026-12-28 本地 RCB-02/03/04 窄后继实际证据

以下均为官方 `5fb316e3` 基线后的独立固定候选真实定向证据，原 c49c/475a 的
历史拒绝和测试失败保留。合流候选复用这些源与测试，不称最后 d2b 已再次全测。

- RCB-02（原 510 B active Result lexical take）：`15b0ccd7fdc0eba1b6b46d07942fa37aec10e3f8`
  实际严格 prepared Unit Refine/物理 SSA+LLVM 正例 1/1（双布局），原负控 PASS；
  原正例 Single 通过但 Project build 仍以 deferred 拒绝。后继
  `57d36cec53b7c21d3115daac34bcfb18fec7b8d9` 实际原样 Single/Project
  check/build/run 两入口通过；原 Project host 窄 admission 测试也 PASS（单真实 user，
  实际 builtin Result 注册与 source-qualified sealed receipt，拒绝错误来源）。
  CG/host/native 是不同门禁，不声称同对象 emitted route 已另验。
- RCB-03（原 448 B 同布局选择）：15b0 实际 FE 正例与 negated、member/companion 负控 3/3；
  原样 native 两入口和 maybe-moved L0131 负控 PASS。`745aabb11168de83b225a0991341638755d7c27d`
  实际两布局 Refine、SSA/LLVM 与同布局独立 formation/未选根 Drop 顺序严格物理测试 PASS。
  不称真实 Project 同对象 emitted route 已另验，拒绝异 layout / 擦除 ABI 范围不变。
- RCB-04：15b0 已实际到达 SSA lowering，但严格 oracle 错把 checked-add 后作为
  closure 退休点，顺序测试失败；实际错同型借用与 moved-root/mutation 负控均 PASS。
  57d 后继改严格 oracle 按 FE 真实第二次调用 CallReturn 交付点验证唯一 Drop，再到
  checked-add，完整两布局 SSA+LLVM PASS；真实同对象 Project Basic 3 Refine /
  0 Compatibility / 0 未分类，object 6376 B / executable 35000 B，stdout 精确 3 B、exit 0。

| 实际候选 / selector | 结果 | stdout SHA-256 |
| --- | --- | --- |
| 15b0c / `original_lexical_result_callable_observes_actual_refine_and_retirement` | PASS | `4a3d5b0ccb28b7d2d738e6a491e4d9bc8f14109749ac22bff60ede3ab3d7a46d` |
| 15b0c / `active_result_closure_take_keeps_moved_and_borrowed_subject_diagnostics` | PASS | `a2a432f955c3346b03b3196890f2fc501acb374687e9cb56911e65c601dca31b` |
| 15b0c / `active_result_closure_payload_moves_to_a_lexical_local` | FAIL | `dce865f74ed00f692fdb9f34f70c8628fd74bdc8e3ad40a431d6fa98c2e4f75f` |
| 57d36 / `active_result_closure_payload_moves_to_a_lexical_local` | PASS | `fadbef647799d034a0c65a3bc8acb9d5ddc0a22b031a45fd8e597ce2be085b5f` |
| 57d36 / `original_rcb02_lexical_callable_take_requires_exact_project_host` | PASS | `be05de6b0cd0f0748ab9dc9d07bcc6a60bd19a9655fdd2544b7ae85f03b498c6` |
| 15b0c / `rcb03_settles_actual_same_layout_owned_capture_choice_roots` | PASS | `0505de225e37fbfecddd9ec6c2156837b4c3b316530a1623eca5b3745e532186` |
| 15b0c / `rcb03_negated_selector_keeps_unsealed_capture_choice_deferred` | PASS | `c4d09e181773f51df483d45afdcdfb0b10f579304a1db3f447aa389ab384d8a8` |
| 15b0c / `rcb03_member_and_companion_do_not_nominate_file_scope_cleanup` | PASS | `c079b920b73bb3660576aa7944de9f24d4d60a81333f3349936fb401f1b2903d` |
| 15b0c / `same_layout_result_closure_choice_retires_the_unchosen_root` | PASS | `b78ce57cef4961f8435be6dc806afc6e4aa571454a32ce153ea3c645234d2b78` |
| 15b0c / `conditional_result_closure_choice_does_not_restore_either_maybe_moved_root` | PASS | `f09295ddf5be648efad77f268afe26ac096169aac044462ffc4af56d505e00fd` |
| 745aa / `original_result_choice_joins_exact_capture_layout_and_drops_only_the_opposite_root` | PASS | `0acadb76e3e1453d8180faabda0560ec76fe8954730a9f4f28d07d30b1cb81a5` |
| 15b0c / `a_same_typed_unrelated_borrow_is_not_the_owned_box_capture` | PASS | `bc859b78db9258d467b3c295d81d1e50df51fabcb7b0646294a34c4167eefdeb` |
| 15b0c / `owned_box_capture_rejects_moved_root_and_mutation` | PASS | `3c0a301599f68cde81ca8b7c4be7e0496d5ddd3a1ba09a860413d7cf467a442c` |
| 15b0c / `owned_box_capture_projection_actual_route_and_retirement` | FAIL | `432242793010cc175af26b96bc74f0aa16a634b353498475aec15a0bdc24d6de` |
| 57d36 / `owned_box_capture_projection_actual_route_and_retirement` | PASS | `b3caba061c77bbd41b2769ef094277dbef1b528d6694420d4150bd483c5d0c56` |
| 57d36 / `owned_box_capture_projection_actual_project_routes` | PASS | `54bfc8214a32b84f2dc7c7ac09d1de2db7c932399f2ca49e6d6550f52723813a` |

以上 16 条日志的 stdout/stderr SHA 均按 evidence 实际字节复核。各候选目录分别为
`e23-15b0ccd7fdc0-actual-20261228-102156`、
`e23-57d36cec53b7-actual-20261228-110114`、
`e23-745aabb11168-actual-20261228-111032`。合流树继承源与测试，包括 RCB-02 host
负控构造因新增四源字段仅补 `guarded_user_quad: None`；不是对当前 d2b 重新运行旧证据。
原 RCB-03 proposal 为早期实施边界记录，不代表当前全部门禁仍未运行。

### 2026-12-28 E2/RCB05 本地合流定向与 strict Clippy 补验

- `43ddc1638c04df59d009c6b33a697791402ec4e5` / tree
  `d43d3bc2019733f8647397a40862fa3477bd1499`：evidence
  `e23-43ddc1638c04-actual-20261228-134358`，实际 14/14 selectors；
  CF 真实 FE / CG / host / native 相邻控制及 RCB05 CG、normal native 五项、同对象 Project
  均通过，文档 2861 Markdown、行数 5046 handwritten Rust / 3 既有例外、fmt/diff、非测试
  CLI compile、workspace all-target check、two-source-unit check 均通过。
  两种 strict Clippy 实际失败于本线 `call.rs:587` 同一 `collapsible_if`，保留失败。
- `d2b3b2d5a81f36f6540833b5644dbe1d1287650f` / tree
  `108aaa28b99b3733347b5663ff70e220ff5efcba`，evidence
  `e23-d2b3b2d5a81f-actual-20261228-135806`：仅等价 let-chain 修复上述 lint，
  重跑受影响 RCB05 完整 CG 及三种公开正例（双入口）**4/4**；实际 CG/CLI 编译、列表、
  feature 与 default strict Clippy、fmt/diff 均通过。前一候选未受影响 10 项证据保留，
  不重复计数或宣称所有 14 项在 d2b 又运行。RCB05 实际 3 个 Basic 同对象 Project
  各 4 Refine / 0 Compatibility / 0 未分类（总计 12/0/0，不归全局普查）。
  详见 [RCB05 窄合同及分树实际证据](../../docs/proposals/rcb05-concrete-owned-identity.md)。
- 证据完整性：43dd 的 identity.json / results.json SHA-256 分别
  `4d69f0c25190bb6c1afbbede49ddc37d2c92b065191ccdc6eccd3c62731c4d57` /
  `ecd66945c5e87eb2ec90c93b55e2f4279768a702f40b929e069ca85095aa94f4`；
  d2b 对应 `2721db093d178a077c01dd98cabc5bf6379f3c6b2dd2fa09e81a0abd873f7324` /
  `50759ae377e0e4fce6d3c52fdc9ab92d0b9f5929dd5044afc8d39914f3f71abb`。
  前后两批 30 + 12 条结果的全部 84 个原始 stdout/stderr 日志及 10 个实际保留的
  编译二进制均按字节与 results.json、artifacts.json SHA-256 核对一致。
  这是本地 E2/RCB05 窄合流候选的分树验收，并非最终统一交付树、远端 CI 或 main 已合入；
  其他合同及跨平台验收不据此核销。


### 2026-12-28 RCB-06 三层直接同步 Borrow 窄切片实际证据

本地已批准的范围仅同一普通、同源、非泛型 Borrow 目标的三个直接 inline lambda，
每层一个 Borrow Int 形参及 Int 返回；内层只能通过立即父环境的同一 Shared capture
重新借用实际最外层形参。复用原两层 SPEC-1360 环境与同步借用规则，不开放一般
深层递归、命名/预绑定内层、move/escape、函数值存储、不同调用目标或新 ABI。

原样 123 B（三层历史拒绝用例）SHA-256
`6358340fb1ee1dbc85d9d33c2979fe8a101792f352e8689162c427d5f89387c0`。
历史基线 `9ea470523e5cc2b595dc078d1114a92f47e39c65` 实际两布局前端已形成
e16/e14/e10，最内层 95..109 仍 UnsupportedNode（未出现实际完成 route）；原诊断
stdout SHA `242521b8be32bba5eaed8b344b7fc96b5ec2d7b45a0c60427982b050d35ca8a2`。
此失败保留，不因历史语料或日志推定支持。

本地窄源与严格 route 测试候选 `1e043c11ef34069951e5b522f1dd8c090cc47a49` /
tree `44735439da9bc974bfb171389676ca3430eecf71`，evidence
`e23-1e043c11ef34-actual-20261228-135440`：实际 CG/非测试 CLI 编译、列表通过，
原 123 B Single 与 Project 双入口实际 build/run 精确 stdout 3 加换行、exit 0；
normal native_cli 5/5（新原样双入口、七个拒绝对照、原三项两层回归）。
新严格 CG 第一个布局实际已记录 5 个 Refine 完成，但源级捕获 End/Read oracle
错误要求直接 LoanId 等同，未识别 checked arithmetic 后的实际 CFG 参数运输，
严格物理断言 FAIL，第二布局及 mutation 未运行。原两个两层 CG selector 在该
批列表名写错，未实际执行（结果文件为 FAIL 缺选择器，不是测试语义失败）。
保留该实际失败 stdout/stderr SHA 分别
`b6a041bb2b9fa0c276ec8d7ebcbaa99d3316727960e14a7262ed702254619d42` /
`08e38876dd7081bdcbfce2309a99abefee074cada173d72fc416a58fdff3f597`。

真实原语料 native 结果（同一 1e043 候选，五 selector，表中为 stdout SHA-256）：

| selector | 结果 / SHA-256 |
| --- | --- |
| `third_direct_callback_reborrows_the_immediate_parent_capture` | PASS `e47d960235d8f379f82d863e719e8e375123946f7b127f5aabd05836006b5e18` |
| `deeper_nesting_and_proof_carrying_captures_stay_rejected` | PASS `4b99cafe9e48ef2c01b18959d6766ed783518bb1177b5edf49a02ee848ad65c7` |
| `child_callback_reborrows_the_parent_capture` | PASS `e1e67ed0c6daa44a9aa0f930421e81f49e744e91355503e56d8b0e0330646f0d` |
| `child_callback_borrows_parameters_locals_and_outer_containers` | PASS `8fe98bfc3cb997b84f2b0fe54f476088b10e9aad4de0bbe0c669626fc24807b2` |
| `child_callback_does_not_take_over_owner_cleanup` | PASS `0cdedb675673d39c7a1d34b4bef1d58be0894d959fdb73ae3bc637f01c078834` |

直接后继 `78f0e47df2b20f43b39642fa240a0377c2fdccd0` / tree
`4f18d5eaf784dbfa454fa93dae7fd38e7004ccea`，evidence
`e23-78f0e47df2b2-actual-20261228-140408`，仅精确改一个 CG 测试文件的物理
oracle：沿真实前驱列核对 same-producer 与 unique origin，保留禁止 incoming/captured
loan 被显式 End 的全真实来源检查，不改生产与 native 测试。CG 实际 3/3：

| selector（实际 list 匹配） | 结果 / stdout SHA-256 |
| --- | --- |
| `third_direct_borrow_lambda_reborrows_exact_immediate_capture_and_retires_children` | PASS `c64a190e41abfb8d7b22d022387f505154e83b08685828c309d6bb9dd22d82e3` |
| `nested_callback_formal_is_reborrowed_from_this_invocation` | PASS `6515e07c8689757e7c3eb916f7e8de35ada4d9f99e86f778d255bf18f6716da5` |
| `nested_callback_reborrows_an_enclosing_binding_from_the_parent_environment` | PASS `47f41962944578cf87db1403f99836b8d2440da4763f6b27cb6449b767d0c3e5` |

严格原样两真实 Unit 布局（非同对象 Project census）均独立核对 SourceId0
的 apply 0..38 / main 39..122 两普通函数和真实生成 PlannedThunk：
外 e16 69..117 F4、中 e14 82..115 F3、内 e10 95..109 F2，均为实际 main
Declaration1 / Item1 / SourceToken0 的 lambda。各布局恰 5 Refine，合计
10 Refine / 0 Compatibility / 0 未分类（此两原样 Unit，不是全局）。
独立物理 proof 确认外形参 x 实际 SharedReborrow、中环境字段 follow→实际 child
reborrow→形成→调用→子 closure 唯一 Drop，随后父 capture/field End；
子临时 view/base 结束与实际 owner 退休顺序正确、不得提前结束来参 loan。
普通 SSA verifier 与 LLVM 真实通过；替换成同类型中层 y 的真实 mutation 普通
verifier 仍通过、专用 oracle 明确拒绝。无效额外四层、错来源、不同目标、
命名/预绑定内层、nullable narrowing、函数值形参拒绝仍由 1e043 native 负控覆盖。

前后候选只改测试，生产及五 native tests 完全相同，故保留 1e043 的 5/5
实际原生证据，78f0 不重复执行；不是单一 SHA 重新运行 8 项。两候选真正执行的
30 个 stdout/stderr 文件与 5 个实际保留的编译二进制逐字节复核均同记录；
1e043 的 identity.json / results.json SHA 分别
`9e05c6ddb4758a8778d8252c7b56324e25d2a78484538ac79bc028f56ae7cc11` /
`a6c62a3a6801f8b9131ed11ecae77f082360630867b75b954364d662203d4176`；78f0 对应
`636ab308265f4c47431a962c9630a4abb68292d2cd5b6388d4c2a40672b316d8` /
`0fea076b708e8480d7084ed8c789cecfb3984ea1bf3c9550446b3dacd25ce408`，实际 CG binary SHA
`abdf6d9ea629dd2375cb85a635d9fa00be32ffb44d79c38f13e5e1e9bbb79aed`。
该窄候选本地验收闭合，仍待统一合批及远端 CI；不启用新 Guide/Spec、不扩大
任意回调或 ABI，也不声明全局 Refine 已核销。


### 2026-12-28 LP-X05 双 invariant 与内层 Break、外层 Continue 窄切片实际证据

本地批准范围仅双 invariant preheader owner 与每轮一个 fresh 条件 carrier，
固定外层尾部增加使用同一个实际 Int 变量的直接内层 while（单一字面量输出及裸 Break），
随后仍为原 outer Continue guard 与自然 backedge。内层两个真实边保留外层代际/根与
原有 cleanup，不能引入新的 root/loan、可变 carry、return、`?` 或任意嵌套效果。

前一候选 `cc280b38713714643ebaf746142929efa4caed8e` / tree
`d46884d496f38cde3cd86eb6d7b88d5e8fbec4ba`，evidence
`e23-cc280b387137-actual-20261228-140816` 实际 FE 编译 E0063 FAIL：
旧 Break-only cfg(test) Probe 初始化缺新字段，尚未运行任何选择器。编译错误 stderr SHA
`b49029c1707575f8dbd7b68ddd41a171bd487be2145d096cdb06c9ee090019c8`；保留失败。
直接后继 `3e73098c1a2499584474e7c236bf9facbaff9ce7` / tree
`9982e5448d5ccc176bdfaafd9509f907b3642b4c`，仅该测试初始化补 `nested: None`，
生产源和新严格 oracle 不变。实际 evidence `e23-3e73098c1a24-actual-20261228-141154`：
FE、CG、CLI 编译及四个实际列表通过，六项精确选择器 **6/6**。

| selector（实际 list 匹配） | 结果 / stdout SHA-256 |
| --- | --- |
| `lp_x05_nested_break_and_outer_continue_observe_actual_owner_tape` | PASS `db8364671226b3665b8d669275433b4a2bfcfab45f7093826958d5567a3a823b` |
| `lp_x05_refuses_wider_inner_scope_and_preserves_moved_owner_diagnostic` | PASS `38d7b1eafe1fbdda1b96043fa5b5d7ebc1651003bdcb20b0bb5a11881ea1c5fd` |
| `lp_x05_nested_break_emits_real_inner_exit_and_outer_carrier_cleanup` | PASS `534e1f6db18accf4961bdb472cd425ada56bcf6883aa3af10ff47f658ffd9692` |
| `lp_x05_nested_break_preserves_outer_cleanup_at_distinct_trip_bounds` | PASS `736130f0ca43ff1c2fdeaa0179ba318cf72729745d4a844554b29f892aa57e23` |
| `lp_x05_nested_break_does_not_hide_moved_root_diagnostic` | PASS `6546e2831ccf8f9ed1a4edfd7bea1153dcacccbe6da50201eb82a5e24af88698` |
| `lp_x05_nested_break_and_outer_continue_actual_public_entries` | PASS `890a5f4e9ad5f8ee8ce74688277c8404bc5129f2228b2b9590838360eadb973e` |

真实 FE memory/rooted 两布局 SourceId0 上实际 outer Statement29、inner Statement22，
根符号 S8/S9/S12。两个布局均保留 raw/public e36 ResourceLifetime deferred，
同时真实对应窄 mixed-loop receipt present=true、diagnostics=[]；不是人为清除
raw marker 或声明任意 deferred 已闭合。内层 e52 Break 的真实 scope 为 inner22、
boundaries [1,2]，外层 e59 Continue 的真实 scope 为 outer29、boundaries [1]，
两实际跳边的 outer roots S8/S9 同代仍 live，jump-local drops 为空，最终 AfterStatement34
严格以 S9→S8 次序退休。严格 CG 独立认证实际 inner header/exit 两边、真实输出临时
借用结束与析构、outer backedge/carrier/cleanup，保留反极性、错目标、错输出和提前
Drop 等拒绝对照；原生四种 trip-bound 正例及 moved-root L0131 负控通过。

真实公开 Single 与 Project 各 check/build/native 均成功，两入口 exact stdout
217 B SHA-256 `b518b3ddd3a79c82c93dd60efebc7985cf815ffe12a5b846e5a2937e5071d4df`，
exit 0、stderr 空。实际 Project 同对象发射 inventory={Refine: 5}，work 为
PreparedMixedLoop admission、SourceUnitId17 / Item9 / Declaration339 / token1，
SourceId0 实际 owner/lowering span 209..732，Ordinary Refine；5R/0C/0U 仅此对象。
证据 identity.json / results.json SHA-256 分别
`d459893a870526113efa7f50ba80d22c033fddb4a3d1e487903c688f2dfaeb9a` /
`fbff3adc2cf9d24e1fb9232fa6a0da7dc3c3eea4fa5c1a762864f0114ced7527`；13 条结果全部
26 个原始日志及 5 个实际保留二进制 SHA 均逐字节与记录一致。
仅本 local 窄子项实际核销，仍待统一合批门禁与远端 CI/main；不外推提前传播、
任意嵌套、outer Break/Return、可变跨代或全局 Compatibility 退役。

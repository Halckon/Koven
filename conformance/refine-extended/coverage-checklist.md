# E3 Refine 扩展语料核销清单

> **性质**：非规范回归索引 · **状态**：in-progress · **读取时机**：核销普通 Unit → Refine 扩展回归时 · **唯一真源**：本页的待核销扩展用例

早期对账基线：main `dd519fc3`（#917，Guide v0.96）。按语义能力分家族，容器或入口只作标签。与 [E2 清单](../ownership-contracts/coverage-checklist.md) 共用源码，但前端接受、Refine/SSA 和原生通过分别记账。这里不改变 Guide 或 v1.0 门槛。

D10 当前剩余真实消费者、生成路由与旧 oracle 退役独立对账见 [D10 剩余核销清单](../../docs/architecture/unit-retirement-d10-checklist.md)，不改变本页历史分母。

## 2027-01-01 · 当前窄合批实际验收与剩余核销

**验收时本地候选（当时待交付）**：`d95692eea1f8fdc349a9b12e05d57b9718204d78` / tree `1963bae5a29535d06ef48388c9a6b9def66c5097`，基于验收时官方 main `6f78252494924d755a0f8bbba8418d08ebb7c19d`（#1030 SPEC-1595 文档草案）。以下是本地 Mac 串行定向签收，覆盖已批准的精确普通能力，不是 main 合入、完整 Linux/macOS CI 或全量 corpus 结果。后文 12-31 旧基线、失败和 68/68 历史分母原样保留；本节仅更新这些有实际新证据的有限条目。

| ID / 当前状态 | 精确已签收的普通路径（不再重复开发） | 仍保留的边界 |
|---|---|---|
| VPL-01 · 本地 ACTUAL，待合批交付 | [原 SPEC-1575](../../docs/archive/specs/1575-v1-nullable-value-places.md) 非空 Resource sibling 窄缺口：具体非泛型 MoveOnly value class，唯一可变 `MutableList<Int>` 字段、本身含一普通非空带 deinit 的 class sibling（可有 Copyable 字段）。一个 ordinary Unit 源形成点，只经实际 Inout value class formal 或具名 MutableList 元素（原局部构造或 Inout formal），直接 add 或精确同源普通 Inout 调用。实际 FE 同分析形成/激活/正常 End 与 root/index/field/consumer，Refine/SSA 真实专用 inline GEP、原存储不换出，再由普通独立 verifier 和 LLVM 验证。当前 d956 default CG 正例 **8 源×2 布局**、物理 root/index/append 及 field/span/receipt 身份变异、邻控、FE 来源与单形成点、feature parity 全通过。原 e6aa native 第4例 computed idx/arg 两者分别触发 UnsupportedNode；独立实际对照确认 literal 带原深层读后缀可运行，首拒系同源 scalar helper 默认 Borrow Int 未被原 Value-only 门接纳，d956 仅修真实 mapped completed Copyable Int Borrow/Value helper、非 Inout。原两个 SPEC-1575 负例转为正例，另三个具名/元素可观察写入与资源 deinit，**5 源×Single/Project** 全原样通过，bounds 单例双入口在后续 arg 前 abort（stdout 仅 i1），剩余原 L0134/L0135/UnsupportedNode 邻控保留并通过。 | 不开放一般 inline projection、nullable/generic/任意 sibling/multi-root 同时借用、swap/replace、逃逸、跨源 helper 或多形成/嵌套/CFG 变异；不改变通用 heap/vacancy/ABI。只核销该窄合同。 |
| MBC01 · 已随 #1032 合入的 ACTUAL 窄切片 | [E2 MBC01 原项](../ownership-contracts/coverage-checklist.md) 的 named Inout Map、`requireValue(...).member(...)?` exact Shared member 返回 owned Result：e6aa canonical strict CG 两布局实际源与物理 reborrow、负控通过；公开原 value-class analogue 的 four calls（含失败与后续 map 写/读）、既有 Inout Map withValue 对照双入口通过。前一旧 f285/3cbd 分树证据不删除，不再次开发。 | 仅原批准具名与 source-qualified 形态；不能据已测 value-class analogue 声称一般 class/nullable/非具名或 arbitrary L0164 放开。 |
| MBC02-B · 本地 ACTUAL，待合批交付 | e6aa ordinary strict CG 两布局真实直接同步 withValue action，Shared Inline field child/normal End 及 source identity；同树 native 三原始 fixture 双入口 exact stdout（old/true 两例、old/fixed/true 一例）。非泛型 MoveOnly value class 的 immutable String primary field，唯一 Shared formal 至多一独立 Shared String 捕获，只允许这一窄 println 作用域。 | 不打开其他 Lambda、mutable field、重入、逃逸、任意 Map 回调或扩大 ABI。 |
| Narrow writer lexical wrapper · 本地 ACTUAL，待合批交付 | e6aa 同一词法单一已形成 Int writer，零参 Unit wrapper 直接一次或两次同步调用；native 四原例双入口（显式/省略 Unit、输出 1/2、10 与空输出），重入/额外存储和回调路径负控继续拒绝。 | 不扩大到普通闭包可写 capture、重叠借用、一般转发/返回/逃逸或新的 callable ABI。 |
| D10-R07 / E3-01 已随 #1032 合入的局部实际消费者 | e6aa 两 canonical CG 布局原 parenthesized nested-key read strict；d956 [真实 Project 原 selector](../../crates/lang-cli/src/frozen_project_routes/v1_spec1424.rs) 实际 authored `read/show/main` 发射3个函数，Basic **R3/C0/U0**，同一实际 object 生成 executable，stdout `A\n`、exit0、逐字节一致，真实 SourceUnit/FunctionId/入边随原回执。 | 仅这一真实 Project；剩余合法 Compatibility/生成实例清册仍按 [D10 原项](../../docs/architecture/unit-retirement-d10-checklist.md#实际证据与当前剩余普通消费者) 独立消缺；不能从 R3/C0/U0 推广为所有合法消费者归零或关闭 SPEC-0341。 |

真实回执按 fixed SHA/tree、group/feature 与 selector 分账，编译通过不计 selector。核对本地原 manifest 的 SHA-256：

| 证据目录 | identity.json SHA-256 | results.json SHA-256 | 实际结果 |
|---|---|---|---|
| `e23-final-e6aa149-actual-20270101-004151`（`e6aa14998f144adcfddb37fe7ba4826bfe6504b7` / tree `e9d1c209ab90b759818bbc6ff74056890ed3330f`） | `d632ca17ccc1292f813a77bcb1d2ed5156763e0030060bada46f75361ffba27a` | `7606a786c7af0c9006b5b74baebca69e0d18bfabaf2ce6be94c22bdd919bfa97` | CG default6 + feature2 PASS；native5 PASS、首 VPL native selector FAIL（case4；留原失败）；未完成 native 序列下一批补验。 |
| `e23-final-d95692e-actual-20270101-005427`（`d95692eea1f8fdc349a9b12e05d57b9718204d78` / tree `1963bae5a29535d06ef48388c9a6b9def66c5097`） | `0ffca7af4bd9d2a9d10f1e202d425f099117fdaba405394576765c7f505629b3` | `95169dd09ba7be1c94ef4741ddb2e848cf0b5b1efe705ba57e89842a32736c78` | VPL default5/feature2 **7/7 PASS**，非测试 CG check rc0；剩余 native **13/13 PASS**（VPL 三 selector、enum 四、FileSink 三、FileSource 三）；e6aa 未受改动的 native5 与此批去重合计 **18/18**，不是一棵树单次全跑。另 std-demand1/1、指定忽略但本轮显式执行的 Project R07 1/1、package registry2/2，分别计，不并入18。 |

**当前真正未核销**：P0-03 的旧初次 raw Direct E34 为恢复标记；后继 acf3 四真实 checked host 已实际通过 ordinary Basic、Refine、SSA/LLVM 窄 compiler-only 门（[E2 回执](../ownership-contracts/coverage-checklist.md)），该精确 compiler-only 窄实施已随 #1036 合入 166add（非完整产物事务或原生/网络验收）。原 c52 路径物理证据不重计；未执行 poll、未生成或执行 native object。原 TM-03b/04/05/06a/07 尚无真门闭合的合法组合仍先对账，只有确认实际缺口才开发；引用的有界已签收条目不再重复分派。E3 通用 Refine 的合法/生成消费者与真实 Project **同对象**路由仍按 [D10 实际剩余清单](../../docs/architecture/unit-retirement-d10-checklist.md) 逐项核销；上述签收不授权新增语言语义、扩大 ABI、删除 Compatibility 通用入口或关闭 SPEC-0341。#1032 的既证 TM-01/MBC01/R07 窄交付与 CI 分账见 [E2 对账](../ownership-contracts/coverage-checklist.md)，R08、X03、R14 与后继本地队列仍待下一批实际核验及交付（各已取得的历史窄证据分账），双平台完整验收未签收。

## 2026-12-31 · 历史 E3 剩余核销清单（按当时优先级；未闭合项继续有效）

**当前基线**：官方 main `5fad120a5ee3efdf84c4a8d9c311365d62d73e1e` / tree `13425ddc9e24f8f3a0c4b23910ba457c41c81e2c`（#1026 已合入）。本页前置清单是当前 E3 分派索引；下方历史证据保留原日期、身份及分母，不再把历史待办当新的未实现。E3 `in-progress` 见 [Roadmap](../../docs/roadmap/by-area.md)，原固定清单的大部分组合已经交付；[known_unimplemented](../known_unimplemented.json) 的 probes/programs 均为空，只代表这一份固定语料登记，不证明通用 Refine、后续合法组合或 D10 全部闭合。

**最新 official main `96583d5d23740c4c066fc0f8ebb74dce1963c30f`**（#1025 sha2 0.11.3、#1027 SPEC-1592/1593、Guide v0.106）：新增 FE/CG/标准源图与 CLI 依赖，以下 5fad 本地分树签收仍为历史精确回执，新隔离合流待受影响定向复验；不可推算当前完整真实路由。

**验收当时本地实际签收，尚未合入 main（历史状态）**：合流代码候选 `42f60de4330138051537b5f64693d1e124f09817` 基于上述官方树。定向串行验收按精确 selector（含 group/features）取最新真实结果，共 **68/68 PASS**（FE 14、CG 37 含 feature、CLI/Project 17 含 feature）。这是连续修复树的去重证据，不是最终树单次运行 68 个 selector：初次失败、随后修复复验、编译与测试列表均分账，不计入通过数。详见下方 12-31 最新回执。#1026 的官方合并 CI 另计，macOS 取消不是 PASS；当时未签收完整双平台 CI，亦未推送/合入此候选；后继正式交付以本节 #1032/#1036 窄合同状态为准。

**证据状态**：`历史 ACTUAL` = 在固定旧树实际通过或观察；`STATIC` = 已实施或复审源码，仍未经过实际新树编译；`待实际` = 已有源码/合同或观察器，尚无对应真实证据；`FAIL(stage)` = 实际首拒，不能用硬拒绝替代合法支持。FE、实际 ordinary Unit Refine 路由、SSA/LLVM、公开单文件与 Project 行为、真实 Project 同对象路由逐层记录；私有/feature-only/prepared 成功不等于普通入口。本表只列尚需开发或核验的有穷条目；复用 [E2 所有权/借用核销](../ownership-contracts/coverage-checklist.md) 和 [残余组合明细](../ownership-contracts/residual-composition-checklist.md)，不重复分派其前端工作。类型能力专项逐项详见 [TM-01–TM-08 及闭包、循环、容器、横向能力核销](../ownership-contracts/type-mode-family-coverage-checklist.md)（该文档在上述验收当时待随本地合流交付，未单独合入 main；后继正式交付见专项现有对账）；D10 的生产消费者、真实 Project/生成实例普查、旧路径退役以 [D10 R01–R17](../../docs/architecture/unit-retirement-d10-checklist.md) 为唯一分派账本。

| ID / 优先级 | 当前证据及实际剩余 | 责任 / 依赖 | 核销门（不扩大合同） |
|---|---|---|---|
| TM-01 / P0 · 已随 #1032 交付窄合同 | 原 16 次 check 通过；Int direct/relay 各双入口共4次 build/native 通过；Long、String、fresh Resource 共12次实际 `FAIL(build)`，UnsupportedNode/UnsupportedSource，无原生产物；Float 尚未有旧原生证据。实施后的当前窄合同已本地实际签收：7d5 树 CG 正例与同类型替换/物理类型变异各1；42f60 树 CLI 正向/负向 selectors 共7。原失败为历史，不再作当前待开发；窄合同已随 #1032 合入 `811f490f`，交付与 CI 分账见 [E2 对账](../ownership-contracts/coverage-checklist.md)。 | E3 callable/ABI owner；共享 E2 的真实交付与清理凭据，不重复实现；TM 明细保留原回执。 | 零捕获 `move () -> T`、零参数、唯一 own callable 形参、直接或一跳。以能力区分 Copyable（Int/Long/Float 代表）、非可观察析构 MoveOnly String、每次 fresh 可观察析构 Resource；真实 Invoke/DirectCall 与同一返回 ValueId、终端一次 callable Drop、relay 不早释、返回 owner 由 caller 清理。双布局普通 Refine/SSA/LLVM、必要负控及原样双入口 native。 |
| RCB-08 / P0 · 窄实施已随 #1032 合入 | 旧原238B `Stored(val callback: move () -> Int)` 双入口 check 通过而 build 失败，旧228B ordinary Borrow 逃逸 L0137 正确拒绝；旧私有工作只证明布局/形成与完整物理切片。窄普通接入及各能力类型的本地真实回执已签收：c52f CG ordinary/private 六 selectors，42f60 CLI 六 selectors；普通返回 owner 证据与 private body/source 证据分账，已随 #1032 合入 811f，历史分树回执不冒充 main CI。 | E3 concrete-field planning/Refine/SSA；复用真实 closure capture、具体 nominal layout 和只读 field；与 TM-01 零捕获 own 形参不是同一合同。 | 单一 immutable owning Fn 字段、一个 readonly owned resource capture；一次/两次直接 Shared invoke；Copyable、fresh/clone String 与每次 fresh Resource 三族，真实不同返回 ValueId、源字段/actor/deinit、输出与 End/Drop/逆序词法退休、holder 最终清理。严格普通两布局与双入口运行；L0137、捕获移动/escape、错误目标/loan/owner 边界不放开。 |
| BR-X04 / P0 · E2→E3 交界 | 原常量下标后二层字段 Borrow initializer 三原样历史双入口 L0162 首拒（含越界/同根写入，未至其目标门）。#1026 已合的是私有观察，不代表默认 `borrow val`。已有真根/index/两级 child/source/owner 私有证明；普通接入后 b60 树 CG ordinary Refine/同对象 native bounds 两 selectors 通过，7d5 树 private feature CG 通过，42f60 树 CLI check/build/run、bounds、拒绝三 selectors 通过。仅原窄合同本地签收，已随 #1032 合入 811f。 | E2 BR owner 交真实 FE 形成/结束凭据；E3 消费同一分析、真实 element/field projections、普通 Refine；不另造一套 private-to-public 证据。 | 稳定不可变 List 根、直接 constant index、两层固定字段；正常/越界/同根写入三原样普通双入口及两布局，真实 bounds Abort、父/子/end 与 owner drop 顺序、L0135 活借用写入负控、错来源/错 field/错分析拒绝。未批准计算索引、写入放宽、逃逸或任意深层路径。 |
| P0-03 / P0 · E2→E3 当前轮资源 | 原 direct/alternative `poll` 在旧门有 ResourceLifetime 等实际缺口；按 [SPEC-1576](../../docs/archive/specs/1576-v1-conditional-owner-drop.md) 已有条件析构基础。c52f 树 compiler-only diagnostic selector 通过，初次 raw Direct 仍实证 E34 ResourceLifetime 恢复标记；后继 acf3 经既有 ADR-0053 同输入重规划，四真实 ordinary checked Basic host 和实际普通 Refine/SSA/LLVM compiler-only 门已通过（[E2 固定回执](../ownership-contracts/coverage-checklist.md)），该 compiler-only 窄实施已随 #1036 合入 166add；不把 compiler-only 当原生执行，不能跑 poll。 | E2 条件所有权/天然 backedge 事实先行，E3 条件槽、真实分支和 SSA/LLVM；与 V1 原析构源码一套事实。 | 精确原638/674B 双布局 selected poll，实际当前代 birth、Ok 移交、Err 保留/结束真实 Shared loan 后自然继续边清理一次；短路/timeout 真极性与 abort 路径、真实 typed formal/receiver、错误分支负控及 verifier-valid swapped-edge 反证。只编译与 SSA/LLVM，不执行网络/无限轮询。 |
| P0-04 / P0 · E2→E3 lexical resource | 原 dynamic/no-outer、可观察析构控制已有真证明；旧固定 `a89d9ed15bb060c61b440536bd55b25a11277e4d` 的预编译 artifact 本轮实跑2/2严格通过，dynamic/noOuter 双布局均实际 Refine，visible control 同对象 native；**历史 ACTUAL**，不是当前5fad/9cd20实际复验。b60 树两 selectors（ordinary conditional owner / visible drop same-object control）已实际通过，原窄合同本地签收，已随 #1032 合入 811f；不把旧 a89 两次再计入本轮68。 | E2/Refine 共同消费 [SPEC-1498](../../docs/archive/specs/1498-v1-rust-book.md) 及1576既有事实；不重复 V1 条件析构实现。 | 原147/101B（公开入口和作者 actor）、visible negative/control 区分、实际 condition/loan/cleanup/Drop 与 SSA/LLVM；本批只补当前树受影响门，旧2/2不重复计。 |
| TM-02 / P1 · N08 结果临时值 | result-long/float/string/resource 各双入口共8/8 check/build/native 历史 ACTUAL，7d5 树原四类两布局8/8 actual strict Refine/SSA/LLVM 与同一对象 loan/end/drop，局部签收，窄实施已随 #1032 合入 811f；不认定这些类型还存在生产失败。原具名、计算、副作用 producer 的 D10-R08 邻控仍独立核对。 | E3 result temporary owner；依 E2 real producer loan/drop facts，复用 N08 与 TM 明细，不与 prepared 路由混计。 | 实际 producer/result owner、RootPlace/Shared、consumer call→真实 End→唯一同一 owner Drop，Ok/Err与资源析构清理；原四例两布局普通 Refine/SSA/LLVM 证据，旧双入口行为只按源复用。仅在当前真实失败后开发，不为形状扩大 scope。 |
| TM-03 / P1 · factory Array | array-long/float/string/resource 共8/8双入口 check/build/native 历史 ACTUAL；Int 已有严格路径；原 Long/Float/String/Resource 两布局在 b60/7d5 的实际失败或 Compatibility 历史回执后，窄迁移 c52f 树8/8 actual strict Refine/SSA/LLVM 通过，并有两个 adjacent negative selector 通过（Resource 与 scalar/text 各自边界）；窄实施已随 #1032 合入 811f；保留 Continue/Break/Return/Exhaustion/Fallthrough 的真实 FE/物理动作，不扩大其它 Array 类型/循环/ABI。 | E3 loop/provider owner；E2 actual element loan/source/carry，依旧 factory Array 既有 route/cleanup 契约。 | 同源两布局 actual Refine/SSA/LLVM，return/break/continue/exhaust真实 provider 与退出 CFG，继续边EndElement而保留provider/source，其他退出按真实 EndElement→FinishProvider→EndSource→同一owner唯一Drop；自然耗尽假边来源与已知负控。不要新写一套 lowering。 |
| TM-03b / 04 / 05 / 06a / 07 / P1 · 有界能力代表补漏 | 这些为既有合法同形待辨/静态门；不是已确认要扩展生产。03b generic nullable/container（Int strict、资源 native 基础）；04 深层投影/Map 字段 String 基础（BR-X04 另行闭合）；05 条件 owner 同 P003/P004；06a 非尾部 borrowed callback RCB07 Int 基础（与RCB08独立）；07 具名 lender Long/Float 四布局在 eb684 已确认普通 C、SSA/LLVM 通过但 named receipt 0，后继 7b3f 原样与改名严格 R/R、SSA/LLVM、Complete3 和同根 cleanup 已实际通过（observer-off 同产物无 receipt，未运行 native），窄实施 已随 #1036 合入 166add；03b、06a 有限同形亦已实际通过并随 #1036 合入；consumer/receiver 其他形态仍先补验。详见 [TM 专项](../ownership-contracts/type-mode-family-coverage-checklist.md)，勿另记已验分母。 | 对应既有 E3 家族 owner，复用 E2 凭据、TM/BR/P0 物理原例；先当前真门与合同判别，再修确认缺口。 | 同一已合法源/实际 owner/loan/callee/布局仅替换能力代表，严格 ordinary route/SSA/LLVM/必要真实 Project；留正确拒绝。04/05 必须沿 BR/P0 实证、不得重复立项；若同形已迁移就只签收，不开发。 |
| E3-01 / P0 · 普通 Refine / D10 接续 | 不是新增一组独立语义开发。固定普通、canonical、冻结 Project 的历史归零不能证明完整语言已迁移；仍有实证合法的 per-family Compatibility 消费者，以及尚待观察的原合法邻控/生成实例。#1026 已交付 bounded CF-X03 ordinary 和 R06 双输出窄项，不重新派；42f60 历史同对象 Project parenthesized nested_key 为2R/1C（read）；后继 267f FE、3cbd 严格 CG 两布局及实际同对象 Project **3R/0C/0U** 已在 [D10 原项](../../docs/architecture/unit-retirement-d10-checklist.md#实际证据与当前剩余普通消费者) 局部核销。另 [E2 MBC01 原项](../ownership-contracts/coverage-checklist.md#p0--当前有限核销本地通过仍待交付真实缺口优先) 记录本地普通 Refine/SSA/LLVM 与 native 双入口实际分树通过，二者既证窄切片已随 #1032 合入 `811f490f`，历史回执及实际 CI 分账见 E2；不重复立项或据此声称全局退役。TM-X01/R08 合法反向 String worker 的历史 MissingFact 已在本地 cb9062a1 原样双布局严格 R/R、SSA/LLVM 与物理清理、原生双入口证实修复；反向 Float 两布局实际 R/R、worker 选值/无 Drop 严格，caller 仅路由观察。具体分树回执见 [type-mode family](../ownership-contracts/type-mode-family-coverage-checklist.md)，本窄片待交付。b7e00a explicit String C/C、Float C/R 双布局 SSA/LLVM 合法为历史实际消费者；后继 963b633 同原形 explicit worker 两类型/双布局实际 R、String caller C、Float caller R，真实 return opposite owner 清理或 Copyable 无 Drop、SSA/LLVM 及原生双入口通过；本窄片待交付，String explicit caller 后继 35ea/同树6d4 原样双布局及改名 memory 实际 R/R、SSA/LLVM，当时余项未完成；后续真实 35ea 原样/改名 rooted 与邻控已分别执行，37fa/041222 原 String exact 双入口原生通过。TM-X03 历史两布局 FE handoff 后 pre-route UnsupportedNode，6ea 唯一辅助 CallReturn Named drop 拒绝；e26/051556 严格双布局及 051910 双入口 exact native 实际通过原批准窄合同。R14 原两 ordered incoming Shared String 输出窄回退已本地严格 CG/native 与真实 Project 3R/0C/0U 通过，见同一专项回执，仅本窄例待交付；历史 35ea 4/20、STOP75 及 9fe7 未验为当时快照；后继实际结果详最新专项原簿。 | D10 [剩余清单](../../docs/architecture/unit-retirement-d10-checklist.md) 掌管 R05/R06/R07/R08/R09/R14 及 R10–17 退役；E3 只修实际第一门归属本阶段的缺陷。 | 先用现有 V1 原 Spec/Probe/验收/真实复写及 Project 源清册，保留原样、实际合法/拒绝、真实 SourceUnit/SourceId/FunctionId/生成入边；同对象 SSA/LLVM 和必要原生证据。只在回退或真实失败时移交相应 owner，路由为 Refine 不等于全局 retirement；SPEC-0341 的关闭由 D10 门禁判断。 |

#### G-DS-009/010/011 · 数据结构真实缺口的有限 E3 核销（2027-01-01，P1）

源记录与 E2 事实边界见 [E2 G-DS-009/010/011](../ownership-contracts/coverage-checklist.md)，official main `9a5b44f487cc8d25597dd5f12f30bf0aede32fd4`。只登记已批准分工；不加入正在执行的旧串行验收，不改变 Guide/Spec 或 ABI。

| ID / 当前状态 | E3 责任及既有工作 | 实际验收门 |
|---|---|---|
| G-DS-009 / P1 · 已批准窄合同，待开发及验证 | 复用 E2 同一真实来源与 continuation：非可空、单根、稳定内建顺序容器元素，`borrow T from this` 的 Shared 结果。不是从 Borrow 元素移出 MoveOnly，不是可选借用、mutation 或逃逸。 | 固定具体合法形态，仅元素类别替换 Int/Long/Float、String、Resource；普通实际 Refine、source-qualified SSA/LLVM 验证与两入口 native（分别核实际 owner/loan/End/析构及 bounds/错源/冲突负控）；不由 Copyable 读值推定 Resource 路径，不普遍放宽 L0136/L0162。 |
| G-DS-010 / P1 · fallback 已交付，普通 Refine 待核销 | `G-DS-010-borrowed-heap-field-receiver.md`（SHA-256 `0f7ee35faebe2c5a46cae79c15d915d6e51a18da46617d7b4890b2e84a9ab969`）：`this.inner.size()` SharedLoan 堆字段接收者；现有 `feature/ds-audit-next` `2659323890f5e1b19b35988e7acdf6d0580cba79` 调整 `ssa/unit_lower/receiver.rs` 并令 `Queue<T>` 组合 `Deque<T>`。#1046 已合入 ff1，旧 fallback 已交付；e26 同形已实际观察 Queue C、Deque/main R，追查普通 Refine 准入及真实 loan 来源，不新写第二套。 | 用原 `Outer/Inner` 非泛型及 Queue/Deque 组合最小实际用例，普通 Refine/SSA/LLVM 与双入口 native、共享借用结束/无意外 incoming Drop，复验既有 collections；原 DS 的 Fixed 标签不是当前验收证据。 |
| G-DS-011 / P1 · E2 实际 deferred，E3 待验证 | 历史 E2 `2b532354c617774d1967e629ae907df58d3cb4f5` 宽修改已撤回；TreeMap 循环内直接 `return replace`，四诊断两布局实际 FE ResourceLifetime deferred，待独立窄合同。 | 直接/条件/嵌套 return 分别核对真实 route、替换旧值与当前 owner、返回/退出清理、SSA/LLVM 和双入口 native；保留继续边/backedge 的拒绝/延迟及负控，完整标准源 borrow_results 和 collections 定向验证均待执行。 |

**历史 PR 对账（2027-01-01 22:03 SGT）**：main `08b7565c`；[#1046](https://github.com/Halckon/Koven/pull/1046) head `a5d5b85f448d5736ccecb03335beae87f3dde2e1` 仍未合入，G-DS-011 宽 E2 修改已撤回，等待独立诊断与窄修复判定；G-DS-010 旧 `receiver.rs` fallback 修改仍在 PR，普通 Refine/SSA/LLVM/native 尚无本轮实际证据。上述两条分支修改为历史，不能签收；见 [E2 原项](../ownership-contracts/coverage-checklist.md)。

**2027-01-02 本地实际补账（非主干全量）**：#1046 已合入 ff1，G-DS-011 宽修改撤回。6ea/044423 四个 G-DS-011 诊断双布局实际 FE ResourceLifetime deferred，未达 CG；e26/051556 G-DS-009 六个 actual L0136/L0162，仅诊断；G-DS-010 两布局 Queue C、Deque/main R，实际 field child loan→call→End、incoming parent 保留、SSA/LLVM 通过，未运行 native，不主张 Refine 迁移。e26/051556 X03 受限非来源辅助交接原样双布局 strict R/SSA/LLVM 已实测，051910 原样双入口 native `kept\nchanged\nkept\n` exit0、空 stderr，见 E2 原项和 [TM 专项](../ownership-contracts/type-mode-family-coverage-checklist.md)。6ea/044423 derived readBytes Result-Elvis direct 两布局 CG UnsupportedNode，split 两布局 SSA/LLVM 通过、未执行 stdin/native；失败的研究诊断模块本批隔离，不改变该缺口或授予新语义，非历史 #929 的回归声明。e26 X04 Resource 旧物理 owner 类型断言失败保留回执；780c/054538 修正测试后 Resource 双布局实际 FE/SSA/LLVM、四 actor Refine、真实具体 owner/deinit 与 caller cleanup 通过（未运行 native），String 双布局既有 owner 断言通过但 override 仍 C；恢复 X04 corrected ignored 诊断。X03 五个既有相邻边界 selector 同回执实际全通过。其余 exact L02/X02 C/C、L03/X06/CL05 与 R09 局部结果见同一专项原簿和 D10；隔离后的新候选未实际重跑，生产源与 e26 相同。

G-DS-008（可选借用返回）仍属 V2 L2；G-DS-012 干净 LRU、G-DS-013 Fenwick 与 G-DS-006 函数值字段由原数据结构线处理，不扩大本轮语言合同。

**非阻塞候选（不列入本轮开发队列）**：TM-06b 固定 Map choice 键值与 Unit 返回、TM-08 ADR-0049/SPEC-1043 Int Copy snapshot 或 RCB05 具体 identity 属有意限定合同，只按原合同对账。更宽跨源 CFG、多代多根 carry、BR-X03b/X05 与非本条 BR-X04 的深层/计算索引，以及 RCB09–12 一般存储、返回/逃逸、容器/enum/nullable 或多重选择返回，仍为候选设计或待确认合法形状。无独立合法原样和合同裁决，不默认开发、不扩大 ABI；已有语义拒绝继续生效。P0-01/V1 SPEC-1574 原件已在历史 `89e1a4145` 双入口运行恢复（输出 `lot42`，见 [E2 原项](../ownership-contracts/coverage-checklist.md)），最新 main `b6ee3f14` 原件复验仍由 V1 线负责，不再列待开发；V1 复写原程序其他缺陷由 V1 线承担，严格 Linux FD 仍归 Socket 线，不在这里重复立项。

**执行顺序**：当前 P0 真失败/已批准窄项的合流真门先于类型代表探针；TM-02/03 以原样证据补验优先；其他有界 TM 仅对确认缺口派单。设计、源码、复审可并行，本地实际编译/测试由单一执行器串行；CI 等待不阻塞其余明确开发。每项只修改本行的 owner、固定 SHA/tree、实际第一门及结果，已核销原例不无条件重跑；最终冻结有限来源与真实路由后由 D10 评估退役。无新 Spec/Guide/ABI 授权，无全局退役或完整双平台通过宣称。

### 2026-12-31 · 本地合流定向验收（最新回执）

同一批准范围的连续修复链，以 group/feature + selector 去重并以最后一次实际结果计数。以下证据目录均为本地 cache/evidence 下原始记录，未重跑测试；SHA-256 为原 manifest 两文件散列。本页仅签收所列固定树及窄门，初次失败和只编译的回执留存，不置换为最后树上的通过记录。

| 原始证据目录 | identity.json SHA-256 | results.json SHA-256 | 实际 selector 结果 |
|---|---|---|---|
| `e23-p0-d10-focused-0e8f79de628e-actual-20261231-181302` | `c068f5f5211adc9c3f64711e9adcc185eda3ea095e9d0e8e421eeaad705bb4ca` | `1f91d403915f5ea48f244323d9f446b506a10f620e9acfb3b9579c3efb352708` | FE12+feature2 PASS |
| `e23-p0-d10-resume-b60fbfe403b9-actual-20261231-193611` | `e084516cade46834a847edc500a1fc4a5adb17e8c5ae0f89395336955d1d753b` | `67758952dd696968fdad2334984c3bf89e3a1bed63bbdbc88593a2b5506664b4` | CG17 PASS/17 FAIL（失败后复验） |
| `e23-runtime-retest-7d5de860fb16-actual-20261231-195145` | `0a0da27d831a6a7acce28691431847fae1f686b415f7ba3a0a48c203b227f0f4` | `d30f51fa4189482f9634ddfccf2a792fca4a31164dc7a77f40ef9145be2e624e` | 编译回执，不计 selector |
| `e23-runtime-retest-7d5de860fb16-actual-20261231-201415` | `0b94e1e3452edb6eec216ea1a5d7359ce4d457705b06ad2ff484697797eb3738` | `bdf288ac15140fe87e66e5e835aa321f6ef70ec06514a9ce5deb9f4294b01719` | CG22 PASS/4 FAIL（失败后复验） |
| `e23-runtime-retest-7d5de860fb16-actual-20261231-201525` | `007001fb90f4d4bad7e3b23438b2a00786f2780280c91b430fdc75c69974960c` | `13f810d066f10c73cf6cd384c81de1fcbad20e4e6418e33aa00bc0c799c80552` | CG feature1 PASS |
| `e23-runtime-retest-c52f0699a139-actual-20261231-202450` | `6f653ba149d41272e2f0b4bc7388afa53befe886abec036e4014c3cf7e1b8ed8` | `e4412c56e669bdce426d6fc874bbc8f9e3abadf90517fbe0e2a467724bd82678` | CG17 PASS |
| `e23-runtime-retest-42f60de43301-actual-20261231-203052` | `86f7c5f4621f159c0a1718bf84ac0786215f63e549125be417f41f37a1d58b55` | `9bed1b587900bc9e0382c98a8dca3553b4a46679d2cee928b14d55c4838bf1e6` | CLI16 + Project feature1 PASS |

截至 42f 的历史去重：FE14/14、CG37/37（含一 feature）、CLI/Project17/17（含一 feature），共68/68。通过数是当时测试断言通过，不等于每个观察均获 Refine：P003 仍 E34 deferred，当时 D10-R07 read 仍 Compatibility，后继局部实际核销另见 [D10](../../docs/architecture/unit-retirement-d10-checklist.md#实际证据与当前剩余普通消费者)，不回填这份历史分母。TM-01/02/03、RCB08、BR-X04、P004 只关闭上表精确本地合同门，继续等待交付；TM-03b/04/05/06a/07 的未核销组合和 E3-01/D10 合法及生成消费者仍按现有有限清单对账。这里不创建额外实现任务、不能关闭 SPEC-0341、Guide/Spec/ABI 不变。

## 交付状态与证据边界

对账基线：main `aaefbdff`（#929，Guide v0.99）。

- [#922](https://github.com/Halckon/Koven/pull/922) 已合入 `3f11e1b0`。head `f887d35a` / base `358a87e9` 的测试合并提交 `ace21b45` 与实际合入 Git 树均为 `adab9308e39b281e01e99fe3bfd64599bf47ce19`；[双平台 Code CI](https://github.com/Halckon/Koven/actions/runs/50600150028)、[精确候选证据](https://github.com/Halckon/Koven/actions/runs/50600150028/job/156147735379)、[F5](https://github.com/Halckon/Koven/actions/runs/50600150079) 和 [F6](https://github.com/Halckon/Koven/actions/runs/50600150058) 通过。证据只对应这棵树和相应选集，不是所有扩展行的复验。
- [#929](https://github.com/Halckon/Koven/pull/929) 已合入 `aaefbdff`（head `49618072`），补充有界的可空 String 多臂 `when`、可空字段和集合读取、Result/Elvis 传播和提前退出清理、同步 `View.map` 等。合流保留 #922 的 Map 借用和 #929 的跨线程标记。旧候选 `c53c941a` 的[双平台 CI](https://github.com/Halckon/Koven/actions/runs/50582058509) 不覆盖实际合入树；本清单不作新主干 CI 通过声明，不代替 CF-01、E3-01 或独立接受条件。
- 历史 #922 候选 `3a25cfd1` 在 `c073a069` 上定向 16/16；其中 inout 子 loan 清理 1 项，safe member/call 与 Elvis 14 项，M09 内层退出 1 项，只用于记录当时的合流边界。[SPEC-1043](../../docs/specs/README.md#spec-1043) 只覆盖 CB-03。

### 为什么这两项可复用现行语言合同

- **N03**：`borrow val nx = n.next` 对稳定字段建立确定的 Shared loan，字段 payload 仍是 nullable；真实 `nx != null` 只缩窄同一借用根，正臂复制标量，两个返回边先结束借用，不转移字段或 owner。
- **CB-02**：Guide 06 的值位置 `if` 只求值选中臂，Guide 07 的普通闭包保持同步非逃逸，Guide 12 的 `withValue` 仅命中实际槽位时调用一次；组合不会让未选环境执行，也不引入新的回调生命周期。

在已核对的窄片内，这两项是补齐现行规则允许的组合，不是启用新语义；归档实施合同的范围和实际组合验证仍分账。CB-03 的内部 ABI 例外不从上述规则推定，单独按已批准的 ADR-0049 / SPEC-1043。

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
| z37 · 已合入 | [#919](https://github.com/Halckon/Koven/pull/919) 已单独交付 Copyable 可空标量字段；对账基线的 [known_unimplemented](../known_unimplemented.json) 均为空，[oracle](../expectations.json) 的 `z37_nullable_scalar_field` 已是 `run_ok`。 | 不重做、不与 N03 词法递归字段借用混核销。 |
| N03 · 递归字段借用 · P0 | [Guide 10](../../docs/guide/10-ownership-borrowing-drop.md#普通借用结果与显式局部绑定) 允许已证明稳定只读 place 的显式借用，nullable 是被借用存储的 payload；[Guide 09](../../docs/guide/09-nullability-errors.md) 约束判空证明，[SPEC-0764](../../docs/archive/specs/0764-recursive-class-refine-storage.md) 是自递归字段布局基线。历史 `7f11d831` 原样双入口通过；`shared_recursive_field_if_keeps_the_lexical_owner` 与错根负例分别覆盖提前退出的清理与拒绝。 | 已随 #922 合入；只接纳具名 Shared 形参、同源非泛型类的直接不可变可空递归字段、词法借用及已证明的直接 if/return；不代替 #927 的 safe call/Elvis、不给更广 N03 晋级。SPEC-0764 不证明该借用，未找到直接覆盖此组合的编号 Spec。 |
| Fold / LP-01 / MP-01 / Q3.2 | [#915](https://github.com/Halckon/Koven/pull/915) 已合入主干 `37750742`；`e747db69` 的改动含 Fold 双调用点回归。 | 不重复验证已合入范围；Fold 使用真实标准库，LP 分文件证据不代表任意同 Unit，MP-01 保留等值键、删除及 Elvis 副作用断言，Q3.2 保留 val/var move 捕获写入负例。 |
| CF-01 / CB-01 / CB-02 · P1 | [Guide 12](../../docs/guide/12-collections-destructuring.md) 与 [SPEC-0288 §2.9](../../docs/archive/specs/0288-map-native-execution.md#29-withvalue-恢复开发与最终验证) 规定 withValue 仅命中时同步一次且非逃逸；[Guide 07](../../docs/guide/07-calls-lambdas-closures.md#捕获方式的选择) 约束捕获。CB-02 的历史 `7f11d831` 双入口覆盖双臂不同 Shared 根、命中/未命中、反转选臂、continue/break、循环后读；选择器 `map_callback_choice_dispatches_only_the_selected_environment_on_hits`。 | CB-02 已随 #922 合入，限实参表达式直接选择两臂，各自证明环境、清理及真实 dispatch；CF-01 正例与镜像在独立 `6c149ca7` 单文件已通过；Project 原样在后继 `27634d91` 已独立通过 1/1，两项证据不属于同树，见[所有权清单](../ownership-contracts/coverage-checklist.md)。CB-01 尚需核对逐臂实际捕获根和调用次数。预绑定、存储、返回、跨层回调与更复杂组合不随之启用。 |
| CB-03 · P1 | 零捕获一跳与捕获环境分开；`dd519fc3` 上的本地诊断 `3f5db0e7` 已观察到真实插值 SSA，旧 effect gate 仍拒绝。候选 `25ae188b` 含 CB-03 三项定向通过，实际回调在单文件原生独自输出 `-37`，同批编译器对字节一致源码的真实 Project 构建与运行也通过，stderr 为空。 | [SPEC-1043](../../docs/specs/README.md#spec-1043) 已按 ADR-0049 的窄范围获批；两项审阅修正已通过本地定向测试。已随 #922 合入，SPEC-1043 验收账本及归档单独核对；其他 E2/E3 项、存储、返回、逃逸及更多布局不随本片启用。 |
| C4 · P1 | [#918](https://github.com/Halckon/Koven/pull/918) 已合入 `d01aad7a`，范围为已证明的 Result 活动字段投影。 | 不重复验证已合范围；不代表严格 Linux fd 签收。 |
| C9 · P1 | [#918](https://github.com/Halckon/Koven/pull/918) 已合入，含具体 Result Copyable enum 字段和 UDP 借入结果标量字段路径。 | 不扩大到所有字段/容器投影；不与 C4 或 Linux fd 合并签收。 |
| BR-01 / BR-02 / BR-03 / BR-04 · P1 | 递归堆根共享拓宽与 Box 活动载荷已有本地路由证据；索引和 Map 借用返回依赖 E2。E3 BR-01 不等同 E2-BR-01。 | 链表/树、Box、错根及 E2 同份源码优先复用；新的 BR 组合仍待最终边界核对，不重复已有入口。 |
| E3-01 · 本地 | 候选 `9f677e7e` 基于 `aaefbdff`：构造参数中的 `while` 提前返回；Mac 上 `constructor_while_returns_before_allocation_in_both_public_entries` 精确定向通过 1/1（单文件与分文件 Project）。此前 `5c82aadc` 在 `358a87e9` 上的 1/1 和更旧基线的 13/13 均为历史证据，不作本轮全套或双宿主验收。 | 本地合流 `c955ce0d` 三项定向已通过 3/3；不是全量、双宿主、远端 CI 或合入证据。其余 Compatibility 消费者按 [SPEC-0341 退役登记](../../docs/architecture/unit-retirement-blockers.md) 单列，不随此窄片关闭。 |
| SC-01 / FX-01 · P2 | SC-01 独立 `fe8d916` 的 `recoverable_conversion_elvis_reads_only_the_selected_edge` 本机 1/1；此独立证据与 `c955ce0d` 整批 3/3 分开记账。FX-01 扩展失败边未核销。 | 只复验实际受影响的交界；FX-01 保留已有拒绝证据，不重复直接入口。 |
| ABI-01 · 有界原项已对账 | [SPEC-1046](../../docs/archive/specs/1046-v2-checked-calls.md) 的 [F02 夹具与 Unit 回归](../../docs/proposals/v2-abi-dependencies.md#f02-首轮直接调用对照)，逐调用核对两个同名 provider 的 Int/Long 实际目标、参数/返回实体、正反输入顺序；[SPEC-1106](../../docs/archive/specs/1106-v2-direct-resource-abi.md) 延伸到两同型资源的真实来源、实际 ABI、返回实体、逆序析构及变异负控。历史合流 `bb85d77df` 定向 3/3，五种普通 Project 正例及 moved-root L0131 负控实测。2026-12-24 对账 main `1128344e` 与 #988 head `c18c205f` 均保留两笔祖先事实，夹具及资源/标量结构回归源码与对应历史版本相同。 | 原跨文件夹具及两个真实同型直接实例的身份与行为已具备历史定向证据，不重复新建、重跑相同用例；普通 Project 行为不证明实际 Refine 路由，当前精确树、其他宿主及更广间接调用、回调/捕获、通用 ABI 不随原项核销。 |
| SPEC-0333 · 已归档 | [正式 Spec](../../docs/archive/specs/0333-static-map-callers.md) 已归档；[#910](https://github.com/Halckon/Koven/pull/910) 的 12 个原源 × 双入口及 4 个 P24 邻控有 28/28 原生证据。 | 不重复分派或重跑，不代替 MP-01、BR-04 或 C9。 |

NET1 的 Linux fd 验收另见 [SPEC-0971](../../docs/archive/specs/0971-net1-tcp-stream.md)：26 份去重探针 × 双入口的严格 Linux 验收未签收，由 Socket 单列。macOS 行为检查、sanitizer 或软件包不能替代逐世代 fd 证据。

## E2/E3 有界回归交付批次

基线 `18935c3d`；代码候选 `fc3f4536cb8fd872f5f6a439e90728e8747cbb1c`（tree
`dd6b1be73238de2c3da55b45f6a4a27b2d8bf875`，22 个变更路径）。只修复现行合同的有界组合，
不扩大语义，不替代 [SPEC-0341](../../docs/specs/active/0341-shared-lowering-core.md) 退役验收。

| 范围 | 本批边界和现行合同 |
|---|---|
| CF-01 互补分支资源清理 | 按 [Guide 10](../../docs/guide/10-ownership-borrowing-drop.md) 保留真实两臂来源；仅处理可认证的一份同级源码内两条互补消费边，不放开任意跨源或多根。 |
| BR-04 Map 字段借用 | 按 [Guide 10](../../docs/guide/10-ownership-borrowing-drop.md) 和 [Guide 12](../../docs/guide/12-collections-destructuring.md)，直接 owned 字段可做已证明的 `requireValue` 词法借用；仍有效的借用阻止消费宿主（L0135），不开放一般字段投影。 |
| 借用 String 打印后返回 Int | 保留经验证的 Borrow String 打印，后续只接纳当前 Borrow Int 形参的 Copyable 读取或现有窄 Int 字面量返回；见 [Guide 07](../../docs/guide/07-calls-lambdas-closures.md)、[Guide 10](../../docs/guide/10-ownership-borrowing-drop.md) 及 [SPEC-1186](../../docs/archive/specs/1186-v1-nullable-integer-when-range.md) 原样夹具。 |
| 字面量 Array 循环提前返回 | 按 [Guide 06](../../docs/guide/06-blocks-control-flow.md) / [Guide 10](../../docs/guide/10-ownership-borrowing-drop.md)，允许原样直接返回当前 Borrow Int 形参的 Copyable 值；保留既有退出清理及计算式负控，不扩大工厂路径。 |
| SPEC-1194 可空枚举组合 | 按 [Guide 06](../../docs/guide/06-blocks-control-flow.md) 及 [SPEC-1194](../../docs/archive/specs/1194-v1-nullable-copyable-enum-when.md)，否定选择器未命中但载荷仍存在时保留载荷，正选择器只窄化已证明的 case；null、A、B(7) 输出 `-1 -1 7`。 |

历史证据分树记账：`b06766d0` SSA **7/7**；`a49139a018` CLI **6/6**（CF-01 加三项对照，
BR-04 原样正例单文件及 Project、新 L0135 负例单文件 `check`）；`be36a24af` SPEC-1194
原生定向 **1/1**（单文件及 Project）。合流代码候选 `fc3f4536` 已独立静态复审，实际只复验
SPEC-1194 原生选择器 **1/1**，单文件及 Project 输出精确匹配，stderr 为空；不把各历史候选
结果相加为合流树通过，不据此声称 Project 实际路由。

最终本地 Mac 验收：在 `fc3f4536` 精确代码树上使用全新独立构建目录，核实使用本候选
`lang-frontend` 后，定向验证 **14/14**（SSA **7/7**、CF-01 / Map CLI **6/6**、
SPEC-1194 **1/1**）。`cargo check --locked --workspace --all-targets` 通过；
lang-frontend、lang-codegen、lang-cli 的 all-target Clippy（`-D warnings`）通过；
全仓格式检查、diff 检查及 Rust 行数门禁均通过。最初共享缓存尝试在执行任何用例前报
`E0599`，不计作验收证据。原生入口用例验证行为，未观测 Project 实际 lowering 路由；
未运行双平台 CI、未推送，不代表全量或主干交付。

**交付状态与固定基线复验。** [#958](https://github.com/Halckon/Koven/pull/958)
实际合入 `38a575aa2`（tree `585a8dd7`）。以下两批为 `77e3a1bc` 固定基线的历史独立新鲜构建，
不等同后续 PR 或主干验收。

| 本地候选 | 已核验 | 未核销 |
| --- | --- | --- |
| A · `1d93c761` / tree `d23240c7` | **30/30**：前端 5、Unit SSA 6、原生 19。覆盖 Map/Range 选择器、N08、RHS 提前退出及 6 个既有交界保护（共享打印、枚举、String 缩窄/拼接）。 | 该历史候选未独立推送；未验证当前主干、Project 实际路由或双平台 CI。 |
| B · LP-01 `98bbe97f` / tree `31649262` | **8/8**：前端 4、SSA 2、原生 2。双入口核对 `i == 3` 保留项 continue 和 `i == 2` 已转移项 continue，并保留旧两根邻接对照；同轮资源顺序与已转移项不重复析构均由原样输出断言覆盖。 | 不覆盖旧 `i >= 3`、任意多根或跨轮；该历史候选未独立合入、未测 Project 实际路由或双平台 CI。 |

A、B 各有专属 target/build，38 项不重复累加到旧树证据；不能据此核销 Compatibility 退役。

[#969](https://github.com/Halckon/Koven/pull/969) 已合入 `6202aa37`；PR head `5c2d943a`
（tree `e09aca02`）另有 workspace check、三 crate all-target Clippy（`-D warnings`）和
**10/10** 定向（前端/Unit 4、原生 6）证据。Linux Code CI 与 F6 通过，macOS 作业取消，
不能作双宿主或合入树全量验收。合入树 `6202aa37` 的 main push CI：Linux 与 F6 通过；macOS Check/Clippy、D10/E2、Preview Producer 通过，Targeted Tests 与 Preview Independent Consumer 取消，汇总门禁失败。这是部分跨平台证据，不记作双宿主全绿。原生行为不等同 Project 实际 lowering 路由。

### 后续组合探针（历史测试计划，最新状态见下方证据增量）

本地测试候选 `8bf3e778`，不进入前述交付候选。以下七项记录制定计划时的预期断言；各用例均准备单文件与 Project 入口。
2026-12-23 的已验证边界及剩余项见下方证据增量，不把历史待运行标记视为最新状态。

| 测试选择器 | 待核对的预期 |
| --- | --- |
| `map_borrowed_string_binary_membership_retains_key_and_named_map` | 借用 String 键的二元对照：`in` / `!in` 命中与未命中，调用后键和具名 Map 仍可用，精确输出 `present / missing / 1`。 |
| `map_borrowed_string_when_membership_retains_key_and_named_map` | 相同输入与输出，用 `when` 选择器核对键借用与具名 Map 生命周期，不从二元对照推定后端行为。 |
| `binary_membership_reads_guarded_nullable_range_values` | 已判非空的可空 Range 右值参与二元成员判断，命中和未命中；空值不执行判断，预期 `true / false / absent`。 |
| `when_membership_reads_guarded_nullable_range_values` | 同样的右值判空和输出，改用 `when` 选择器；不同于此前的可空主体。 |
| `when_range_endpoint_result_propagates_original_error_before_any_later_effect` | 下界 `?` 传播原 `Err(71)`，失败时不求上界、不执行尾部；较早匹配分支不求两端，正常命中与未命中保留完整输出。 |
| `mixed_loop_invariant_outer_owner_outlives_both_fresh_carrier_edges` | 0/2/4 轮对照，外层不变 owner 在循环后可读，每轮新 carrier 在正常回边和 `continue` 上按保留/转移的实际路径各清理一次。 |
| `mixed_loop_continue_cannot_reuse_a_consumed_outer_owner` | 将外层 owner 移交后立即在 `continue` 分支读取；预期 `L0131` 精确指向注入读取的源码及字节跨度，不拿循环后读取代替。 |

**具名 Value 实参（复用历史证据，待新树验证）。** `775f246f`／`94175ddd` 历史批次在
Rooted 与 MemoryDocument 两种 Unit 布局验证了有界 Refine 路径。后续候选 `bb2a3424` 的
生产检查与单根用例文件和 `94175ddd` 逐字节一致；当前双根测试仅把具名右根那项的预期改为
Refine，同根重复移动负例保持不变。不放开一般具名实参；本候选未构建，历史 Unit 证据不算
本候选验收或实际 Project 路由。

**逆序具名实参的词法求值（历史证据，待新树验证）。** 历史修复 `262a2381` 的定向测试
**1/1**，路由日志分别记录两种 Unit 布局中 `nextB()` 和 `nextB(9)` 完成 Refine，共四条。
后续候选 `63cd66a5` 复用该生产文件，仅覆盖普通无后缀位置 Int 字面量；测试保留 B → A
求值、ABI 槽顺序与清理断言，未恢复观察桥。当前候选未运行，不是 Project 路由证据。

每项记负责人、原始源码/选择器、候选 SHA、入口、路由、SSA 和原样行为，按证据分层核销。复用同合同证据，只有相关源码、实际入口或最终合流变化才补定向验证。未运行、失败或取消不能记通过。


### 2026-12-23 本地证据增量（尚非 main 交付）

本次增量以 main `6202aa376ef78c4c2fdb075378abb5ac624a5197`（#969 已合入）为共同基线。
最近最终候选基线 main 为 `2d67cfb3122bba2565929ab12cfc1401dced9515`（前序 main `d11a337b` 的 #972 无本批文件交叠）；以下仍按各确切候选归属，未视为后续 main 签收。
以下每批的结果只归属指定本地代码树；不同树的计数不相加，不替代合批后的验证。
旧 #969 本地与 PR 证据仍见上节；macOS 作业取消不等于双宿主通过。

| 清单与候选（SHA / tree） | 本地实际结果 | 下一核销条件与非目标 |
| --- | --- | --- |
| E2 CF-01 · `be70d2fc36b726d4c56393ea330f81a410d55304` / `0eca89d1370170b8a96f37a9310bb7142343e49f` | Project 定向 **6/6**：`project_complementary_conditional_resource_resolves_split_sibling_sinks` 在原先失败的真实三个 authored sources（entry 与各一份直接消费函数）通过；L0131 错误复用、额外无关第三/第四源码、同 sibling 与清理顺序邻控均保持。 | 此窄 slice 已本地核销，待合批/PR；mixed caller+sibling 的有界夹具初始 `50d81a3a` 两种方向失败；修正 `0c0dc1b2` 实际定向通过两源码两方向的私有 prepare_project_unit receipt/准入、公开 Project 原样和三项旧 split/无关 source/L0131 对照；此窄片本地核销待交付。任意跨源 CFG、额外根或依赖源码仍未放开。不从 Project 行为推定全函数实际 lowering route。 |
| E3 Map 借用 String 成员选择器 · 同 `be70d2fc` | 定向 **8/8**：新增 FE scope/形参身份 2、Unit 实际 Shared 槽 Refine 1、二元与 `when` 双入口行为 2，旧 Copyable/清理与提前返回邻控 3。`map_borrowed_string_when_membership_retains_key_and_named_map` 由 deferred 恢复原样行为。 | 仅同一当前 callable 的两个具名 Shared 形参、一个 contains 选择器加 else；保留 own/inout、外层捕获、grouped/computed 与多选择器拒绝。一般 Map 字段投影、任意生命周期或 Project 路由不随之核销。 |
| E3 Array 工厂元素或 Borrow Int 形参返回 · 同 `be70d2fc` | 定向 **2/2**：`factory_int_array_element_and_formal_return_routes` 实际 Unit 路由与 `factory_int_array_return_copies_element_or_borrow_formal` 双入口原样输出。该树 workspace all-target check、三 crate all-target Clippy（`-D warnings`）均通过。 | 仅实际 Int Array 工厂/元素或当前 Borrow Int 形参 Copyable 返回；不开放其他工厂/元素所有权或任意计算式早退。未测真实 Project lowering route。 |
| E2 LP-01 · `1c11614f1db15214b42dd7d84e2e63920dab53fd` / `fcd524425507d1d930424f91e969ed1a0400553b` | 定向 **13/13**（FE 5、公开原生/诊断 8），workspace all-target check、三 crate all-target Clippy（`-D warnings`）通过。原 `mixed_loop_invariant_outer_owner_outlives_both_fresh_carrier_edges` 的 0/2/4 轮双入口，通过同一外层不变 owner 与每轮 fresh carrier 的自然/continue 保留或转移，原样输出与清理顺序核对通过；已消费后复用仍 L0131，旧双/三根同轮及 break/return 邻控均通过。 | 仅一个不在循环内读取/修改/移交的不变外层具名 owner 与一个 fresh carrier。在该历史树上，更一般多外根、跨轮生成/替换、活外层 Borrow 组合、外根与同轮 peer/回调组合以及历史 `i >= 3` 形状仍未核销；下方另记后继 common-tail 窄片。不把 break/return 旧邻控视为新 outer 路径证据。另 `50d81a3a` outer + fresh carrier break 正例失败、已消费外根循环后复用的负控通过。后继 `0c0dc1b2` 定位两 Unit 布局实际 Break callback、自然及 header exit 同 owner，四项 flags 均为 true，当时尚有一项 deferred、未发布 plan；只诊断通过。后继 `4c8710b6` 以真实 Break receipt 与原始退役证据完成生产有界路径，原 break 0 轮/移动/保留双入口、L0131 负控及旧 outer Continue 与普通 break/return/0 轮邻控均通过；raw 普通诊断的 deferred 保留，不将旧 Continue 凭据替代 Break 凭据。此窄片本地核销待交付。 |
| E3 L1 可空 Int Map key · `59b38e171ed1ba25c5ec53f68e786f6e72ca5b6d` / `532b301223bcb5f4be9dc475d9c9dde19751328a`；夹具修复子树 `ea93724d27e4faf3d4fa0994a664f11ede311e1a` / `a1ce1658cba91bd0e95add811e02b37ec5ca1948` | 59b 树 workspace all-target check、四 crate all-target Clippy（含 lang-codegen-kernel）通过；Rust/原生定向 **9/10**，唯一失败是测试字符串语句分隔 L0169。F6 Lean 1 slice（6 theorems）及 Kani map-key kind 1 harness 通过。ea 树仅修复夹具换行，原失败 `nullable_int_map_key_identity_follows_actual_unit_query_registration` **1/1**，验证真实 InlineNullable 与登记 MapResult 共享表示身份的实际 Unit Refine。原生原样检查 null/zero、重复键/查询/扩容/删除以及失败与缺失分离；inactive payload 与普通结构体对照保持。 | 仅根层 non-niche nullable Int，其余 nullable key 类型、嵌套 Nullable、Niche、一般 Hashable 与 Map ABI 不随之开放。9 项和形式化证据归属 59b，1 项归属 ea，不宣称 ea 全量或双宿主已验收。 |
| E2 CB-01 · `291cffc74257e59ba4d08c64754fef7543142b69` / `4e144e12539c8917a854737ca9cd2ea3f1e3a7fe` | 修正真实普通 Member 读取完成点后，workspace all-target check、三 crate all-target Clippy（`-D warnings`）与定向 **6/6** 通过：FE 3 项（原样、own/inout 不发凭据、三条 holder 清理记录缺/重负控），实际 Unit SSA Refine 1 项（两布局，真实 0/1 槽借用、逐臂原环境与两根在合流后仍存活），公开单文件/Project 2 项（原样双臂各 0/1/2 次精确原生输出、逃逸 L0137）。此组不与初版结果叠加。 | 此有界 retained-root 同步回调片已本地核销，待合批/PR；更多捕获、一般预绑定选择器、存储/返回/逃逸、跨层转发或任意回调计数仍独立。仅 Unit 实际 Refine 与 Project 原生行为，不宣称真实 Project route 或双宿主已验收。 |
| E3 L1 可空 Int Map key 的二元/when 补充 · `c2fac7de`（`ea93724d` 子树） | 在合批 `a59bc071` 上二元控制通过，两条 when 原生入口 UnsupportedNode；后继 `1389769e` 的两条 when 双入口实测通过（含较早 null 匹配时不求值 receiver），FE 两项及 String/Range 邻控通过。Unit 新增路由测试到达实际 SSA 但误将默认 Shared Loan 形参断言为 Value，失败。仅测试修正 `5c1b18de` 在后继 `9b878033` 实际通过：两布局、两种真实 key 表示身份、完整 wrapper Read 源自原 Shared 形参、早期 null 的 CFG 不可达 receiver。 | 此 Unit 路由证据与前述历史双入口原生行为分别归属各树；生产代码在刷新中保持，未在 b512 基线上重跑原生。只核销根层 nullable Int 已有合同，不预认一般 nullable Hashable 或 Project 实际去向。 |
| E2 BR-04 Map-field Shared child · `e77c2381` | 旧 #958 直接 Map 字段已合入；新两项在 `a59bc071` 上正例失败、`map_field_result_child_prevents_consuming_its_owner_before_child_use` L0135 负控通过。在 `1389769e` 上追加 Unit 诊断测试失败（Pair 夹具 L0121），测试修正 `1b4` 在后继 `9b878033` 诊断实际通过：rooted canonical Pair 的 parent/child 同 origin，先结束 child 后 parent，非 Legacy 准入 Ok；Legacy 和实际 Unit lowering 在更早的 Pair 表达式拒绝，未抵达目标后序消费。 | 后继 `490e0024` Pair 单变量 parent-only 控制实际 rooted Unit 两套准入均 Ok 且成功 lowering，当时原 child 路径仍失败；修正合流 `8fcdbc4d` 上原 child/parent 都实际通过 Unit 准入及 SSA 来源/借用链验证，原 child 正例双入口、存活时消费 L0135、whole Map 负控与 parent 旧邻控通过。此窄片本地核销待交付；复用已有 direct field，不扩展一般投影、跨源借用或 Project 实际去向。 |
| E3 N02 · MoveOnly enum 活动载荷跨循环借用 | `1389769e` 的 `borrowed_active_enum_payload_survives_while_jumps_and_post_loop_read` 实际单入口 InvalidModel，Project 未到达。诊断测试 `85f9` 在后继 `9b878033` 实际通过：两个 Unit 布局的 inspect 均 SSA verify Ok，main 均 InvalidModel、span None。 | 后继 `490e0024` caller 对照实际两布局最终 verifier 各执行一次，原双 owner 各 ValueUnavailable + MissingOwnedExit（共 4 项）；分别委托其中一个 rematch 至独立函数后各剩另一个 owner 的 2 项，定位为逐 owner rematch 验证错误。修正合流 `8fcdbc4d` 实际先结束活动载荷物理 loan 再执行具名 owner drop；原样与 delegate A/B 两布局各通过，共 6 次最终 verifier 均执行一次且零错误。原始单文件/Project 原生双入口及 L0165/L0133 负控通过；只核销此有界形状的本地 Unit/行为证据，非 Project 实际去向或一般跨循环活动载荷。最终合批后 `8422161a` 另修正稳定具名 owned enum 的连续活动 case 匹配，真实 Unit 复验通过：按声明根 storage 认证 rematch、各实际 payload loan 先于 owner 清理结束；原样多 String 插值保留 owner 的双入口与 L0165/L0133 负控均通过。仅有界 named-owner rematch，不开放一般计算式 receiver、委托/跨作用域或任意 rematch。 |
| E3 nullable Int List membership | `1389769e` 新双入口原生探针 `nullable_int_list_membership_distinguishes_null_zero_and_absence` 通过。 | 只证明已测语义，非 Project 实际 lowering route 或更一般集合作用域。 |

**合批状态（当前本地，按各树分别计数）**：

- `a59bc07159bed97cfa066ccd2cb28a2999e3bf5d`（tree `3d2588d723b83b958f3294b0a9e79c7ec479ff86`，基线 `0c7ddfdc`）：workspace all-target check、四 crate strict Clippy 通过，定向 **9/12**。LP 原样、CB Unit 及公开行为、Map String、Range when、L1 实际注册身份、反序 named Borrow、L1 二元控制及 BR L0135 负控通过；两条 nullable Map when 和 BR child 正例失败。
- `1389769edb102be3744c7bac4ca6969f3b9d4bea`（tree `3a135259f7c46214e110367751c14964967df9a9`）：workspace all-target check、三 crate strict Clippy 通过，定向 **7/10**（Map when 双入口 2、FE 2、String/Range 邻控 2、nullable Int List 1）。其余三项分别为上列 Unit Map 表示误判、BR Unit 诊断夹具和 N02 原生缺口。
- 后继 `c220` 合流三个 tests-only 修正/诊断（`5c1b18de`、`1b4`、`85f9`）静态复审通过；原树未运行，后续刷新为 b512 基线。
- `9b878033a03099d2f973af9b37626892e2bd0881`（tree `19154917e6d0fd9899fe7eebdfdd39e6d4c478bb`，基线 `b5128083`）三个定向 **3/3**，仅一个实际 Unit route 正例（L1）及两个定位诊断（BR/N02），未把诊断计作功能通过。当时下一次单变量控制构建因磁盘仅 38.19 GiB 暂停；后续已恢复验证。
- `490e0024fd9b6688e45bfa4a5476b124624c4f3d`（tree `83ec215f72e96ee9db39cab927072ad40c85f8f8`，基线 `d11a337b`）单变量控制定向 **2/2**，仅 BR 与 N02 实际定位诊断，结果见上表；当时两项功能仍未闭合。
- `8fcdbc4d4290b4ba628ec90632e3df479b003c3f`（tree `7503d76238e077ed99066ee83c81119630068432`，基线 `d11a337b`）两项修复合流实际定向 **11/11**：BR 原 child/parent 实际 Unit 2、whole Map 准入负控 1，N02 物理 loan/drop 与活动分支来源 Unit 2、原样及两 delegate 最终 verifier 1，公开原生/诊断 5（BR child 正/反、直接字段旧邻控、N02 原样及 L0165/L0133）。首项与恢复后 2–11 均同一确切树；这不是独立历史计数叠加。尚无后续 PR/main 或全量签收，未在此树声称真实 Project lowering route。
- `50d81a3a5fe60aeea373c734d2fc070f8d637713`（tree `cbec0141f9ec4c262a6cc2caa10fc57bdac66ae1`，基线 `d11a337b`）：组合探针 **1/4**，LP break 后误用负控通过；CF local/sibling 两方向、LP outer+fresh carrier break 正例三项实际失败，确认为待补组合，不记为通过。
- `0c0dc1b22211dcde4de4669be7ae6cd0164e7652`（tree `21b37aad6e11a94797d9cefff7bd735735fbb2b1`，基线 `d11a337b`）：定向 **7/7**；CF 私有真实 Project prepare receipt/准入 1、两方向公开 Project 行为 2、三项旧邻控 3；LP 实际 Unit raw-edge/header-exit 定位诊断 1，两布局均四项 flags 为 true、仍一项 deferred、无发布 plan。CF 此有界组合本地验证；LP 仅定位，不作新功能或原生正例验收。此组不叠加旧树，也非全局 Project route 或 D10 退役证据。
- `4c8710b6567f8ee1717db93d4fc58ae819d3fa2d`（tree `43bb6edb18dd8f047c4b5797675cbc7939b85748`，基线 `d11a337b`）：LP Break 修正实际定向 **7/7**（FE 3：生产 receipt+原始退役、raw ordinary 诊断保留 deferred、旧 Continue preheader 区分；公开原生/诊断 4：原 break 正例 0/move/retain 双入口、L0131 负控、旧 outer Continue 及普通 break/return/zero 轮）。仅一个 invariant outer 与一个 fresh carrier 的有界新 Break 路径，不开放一般跨代际、更多 peer 或新 return 组合；当时额外 multi-string 补充探针尚未运行；后继最终合批已见下项。仍非 main/PR 交付、Project lowering route 或全量验收。
- `8422161ab053f9b7e00fa36c19c2ce28d4099ec8`（tree `a40ded584e4c3b8e1c64a2292272581311668740`，基线 `2d67cfb3`）：最终 N02 有界 rematch 修正定向 **3/3**，实际 Unit `retained_owned_enum_case_rematch_uses_declared_root_and_ends_payload_loans` 及原样双入口 `owned_active_enum_interpolation_borrows_each_payload_and_retains_owner`、L0165/L0133 `active_case_borrow_does_not_expose_inactive_or_owned_payloads` 均通过。此前定位诊断不计为功能通过或本组新增结果。该确切树 workspace all-target check 通过，strict Clippy 因 CLI 测试 `ok().expect()` lint 单独失败；后继测试 lint-only 修正见下项。尚非 PR/main 交付、全量或 Project 实际 lowering route 证据。
- `c7eb77922786d85c4fd850b3e8edb8af19ce6b4d`（tree `3ba3400d46b0c195e5be8f483a67d475e8f8afd9`，基线 `2d67cfb3`）：较 `8422161a` 仅修正 `crates/lang-cli/src/unit_build/tests.rs` 的上述 lint，四 crate all-target strict Clippy（`-D warnings`，1m22s）与 `cargo fmt --all -- --check` 实际通过。生产源码未改变，原 3/3 与 workspace check 仍按 8422161a 归属；后续独立只读文档/diff/行数门禁尚未执行（外部 Cargo 占用，预检暂停），不得预记全量通过。

CB-01 历史对照（不计入修正后 6/6）：`be70d2fc` 的公开 L0137 负控通过、正例 UnsupportedNode；`849a3f8e`（tree `9710ed2d`）在原样两种 Unit 布局定位 selected UnsupportedNode、保留两个原始 Shared capture 与真实 0/1 槽；`595a7bb1` workspace check 通过，strict Clippy 因公开类型缺文档失败，未启动定向；doc-only `c09046bdecea46a7d8f6fe1a238fa6e84a9a40fa`（tree `9494dc640ec043a2ecf8659add72669ddeced533`）strict Clippy 通过、定向 **11/14**，原样 FE 公开凭据、Unit 路由、原生正例三项失败。原始 retained raw receipt 已形成，最终清理行实际属于 Member id 而非 receiver Name；`291cffc7` 修正该身份并取得上述独立 6/6，不将 11/14 改记全绿。

`849a3f8e` 上 LP-01 原始 raw observer 亦实际 **1/1**（与 CB 诊断分开）：只观测真实 begin/split/continue/natural 状态与外围原始词法 drop 行，不生成执行授权。该历史观察不替代 1c116 的生产路径证据。

**LP-01 · 外层 owner 在共同尾部的同步 Borrow（本地有界核销，待合批交付）。**
基线 main `cb193bbb17656eaee85ed7fa818eb9c83d06d8ae`；测试原样为
[`lp01_outer_live_fresh_carrier.ko`](pending/lp01_outer_live_fresh_carrier.ko)
仅在条件消费 fresh carrier 后、原 continue guard 前插入一次 `show(outer)`，
沿用循环后对同一 outer 的读取及唯一原词法退役。旧 `35b135e760f207270e02fa3bad5b55f0a0e15352`
（tree `9ee7dad3c58d20d73ffd198c78e13a7efb9919e0`）实际 **7/10**：
FE、prepared SSA 测试均已取得真实 sealed common receipt，但错误地要求 ordinary deferred 产品公开
direct-call end，原样 native 单文件因此报 MissingFact，未到 Project；另七项原有邻控通过
（FE 2，外层 preheader 与 Break receipt；公开入口 5，旧 Continue/Break 正反及普通 break/return/零轮）。
日志 `e23-lp-witness-35b135e7.7mve4843/01–10.log`；不把旧失败记为通过。

修正候选 `88f6a31b31a0a8bc8a81a63c09f0ef69cae48050`
（tree `86fb39da7e23f9f5d6f53239a5db8d91ba21f3b1`）实际重验原失败项 **3/3**，
未重复旧七项（日志 `e23-lp-scoped-end-88f6a31b.iwvg5m31/01–03.log`）：

- FE `mixed_loop_outer_common_borrow_seals_actual_call_return_on_original_generation`：两种 Unit 布局
  封存原代际和真实完成 tape 上唯一完整 CallReturn EndCallLoan（同 source/call/argument/root，
  先前 drop 与 call-loan end 均为 0），普通 deferred 产品仍不公开该行，旧普通入口拒绝与 nonce 隔离保留。
- SSA `lp01_common_outer_borrow_emits_actual_prepared_refine_chain_and_both_cleanup_edges`：
  两种 Unit 布局使用原生产 mixed-loop prepared Refine 路径，验证实际 outer RootPlace → Shared BorrowBegin →
  正确 DirectCall → BorrowEnd；同一物理链在真实自然/continue 两条 fresh cleanup 边之前闭合，
  外层 owner 原词法退役不变。此为真实 prepared Refine 发射/验证，不是普通 Unit 或 Project 的全函数路由普查。
- CLI `mixed_loop_outer_common_tail_borrow_ends_before_each_fresh_cleanup`：
  原样单文件和分文件 Project，0/4 轮以及两种 guard 精确覆盖保留/转移 × 自然/continue，
  原样输出、清理顺序及退出状态核对通过。

只核销一个不变外层具名 owner + 一个 fresh carrier + 同源、普通一元同步 Shared 读取的共同尾部，
不开放跨外层代际重新生成、替换、多外根、新 peer/回调、读取与 Break/return 的任意组合。
历史合流 `9ce9552d` 当时另含 BR collector 变更，尚待其实际合流冒烟/门禁；后继合批见下节。上述结果归属 88f6 与 35b，
不相加为最终树验收，不是 PR/main 交付、实际 Project route、双宿主或 D10 全局退役证据。

**其余历史窄片的独立定向记录（未计入最终合批）：**

- **CB-01 · 回调实参与已有 Shared 标量的两种位置顺序。**
  `dd0e527fef62250705451f9824c4951b89d269b6`（tree `f52374e2dbc0eb401aa3466476b8f1b9180931e8`，
  基线 `a958b736`）CB 专属 **9/9**：FE 4 项（callback-first 及原顺序的真实位置 loan、原 Shared 标量形参、
  唯一 holder 行的发布约束）；Unit 2 项（`callback_first_cb01_retains_both_roots_through_actual_refine_delivery`
  与原顺序对照的真实两根 Refine 交付）；CLI 3 项（两种顺序各自 0/1/2 次的单文件/Project 行为及 L0137 逃逸）。
  日志 `e23-future-dd0e527f.3lv3xfmh/01–04,06–07,12–14.log`。
  整个历史批次实为 **10/14**，另有 BR 负控 1 项通过，BR/LP 正例及 N02 Unit/native 共 4 项失败。
  此窄片本地核销，不计为主干、最终树或真实 Project route；一般预绑定、其他实参形式、存储/返回/逃逸不随之开启。
- **N02 · 已缩窄活动 enum 的原具名 owner 继续传给根 Borrow formal。**
  同上 `dd0e527f` 的新 Unit 与 native 均 UnsupportedNode；后继
  `3ed49f0c6720300b3c374adb2e8117091bb923ae`（tree `f54d4a20325e7c04749b974a0f8e3d13f76e69d5`，
  基线 `a958b736`）N02 专属 **5/5**：
  `retained_active_enum_case_borrow_formal_uses_same_live_root_and_ends_before_drop` 实际 Unit、
  `retained_active_enum_case_can_be_passed_to_root_borrow_formal` 双入口原生；
  原活动 case rematch Unit、原插值保留 owner 双入口及 L0165/L0133 负控三项亦通过。
  日志 `e23-br-lp-n02-3ed49f0c.16j8va2h/04–08.log`；该树其余三项为 BR 两条和 LP 一条定位诊断，
  不计作额外功能验收。只核销稳定同一活根的有界同步 Borrow formal，仍待合批交付，不放开一般 receiver、
  跨作用域借用或任意 rematch，非实际 Project route。
- **BR-04 · Map 字段结果的具名投影 child。** 新正例在 `dd0e527f` 单文件 UnsupportedNode，
  原 child 活借用 L0135 负控通过。后继
  `71e3838923529460c99d1ab76942d0083f9f9e28`（tree `51629bf871d1007d5d57ae6fd736f4cee72a0472`，
  基线 `cb193bbb`）阶段定向 **3/3**：FE
  `projected_print_marker_requires_one_exact_normal_record` 与
  `projected_print_marker_does_not_substitute_a_different_checked_operand` 保留真实取得、唯一正常记录和错 operand 拒绝；
  parent-only 实际 Unit 诊断 `projected_map_field_parent_only_reports_actual_unit_boundary`
  核对原 receiver 同源 root/field、实际 print Shared loan、普通 CallReturn end（drop/end 先前计数均 0）已发布，
  parent binding 后续词法结束独立。两种 binding 准入均 Ok，但实际 projected Unit 仍在原
  `mutableMapOf("key" to Packet("left"))` 报 UnsupportedNode，诊断通过不等于后端或原生通过。
  日志 `e23-br04-pub-71e38389.qgd63h9_/01–03.log`；仅前端 publication 阶段有证据。
  该历史树仍待实际严格 Unit/SSA、原 child 全链和双入口正反验收；后继有界验收见下节，不核销一般投影组合或 D10 退役。

### 2026-12-24 合流交付前的本地验收

基线 main `769de5c30673e9f06264bdff1c2cdbaffc0742be`（#979）。确切合流
`ef51dfd732eb2727cab085fe04d6644c3befd7c5`（tree `456aeb52059d843c37fe1dd49eff06c076ae90c4`）
macOS 本地定向 **12/12**，日志 `e23-final-ef51dfd7.tfbeoboo/01–12.log` 各一条 exact selector、各 1/1；
先通过 01，后续恢复 02–12，未重跑 01。计数不含历史诊断或历史窄片。

| 日志 | 实际定向验收（选择器末段） | 本地证据边界 |
| --- | --- | --- |
| 01–02 · BR-04 | `projected_map_field_parent_only_reports_actual_unit_boundary`、`original_projected_map_field_child_reports_actual_unit_boundary` | 原样 parent-only 与 child 实际普通 Unit lowering、Refine/物理 loan、唯一 CallReturn 与独立词法结束，严格验证通过；不是 Project 路由。 |
| 03–05 · BR-04 | `map_field_result_projected_child_ends_before_consuming_its_owner`、`map_field_result_projected_child_prevents_consuming_its_owner_before_child_use`、`map_field_result_child_ends_before_consuming_its_owner` | 原投影 child 双入口正例、L0135 负控及旧具名 Name 邻控通过。 |
| 06、07、12 · LP-01 | `mixed_loop_outer_common_borrow_seals_actual_call_return_on_original_generation`、`mixed_loop_outer_common_tail_borrow_ends_before_each_fresh_cleanup`、`lp01_common_outer_borrow_emits_actual_prepared_refine_chain_and_both_cleanup_edges` | FE 原代际封存、原样双入口行为、prepared Refine 真实共同尾部及双清理边通过；不把 prepared 路径等同于普通 Unit/Project 路由普查。 |
| 08–09 · #979 邻控 | `value_class_string_field_interpolation_and_generic_display_on_both_entries`、`inout_mutable_map_read_ops_and_subscript_write_work_on_both_entries` | ValueClass 插值/Display 与 inout Map 读写的双入口行为通过。 |
| 10–11 · N02 | `owned_active_enum_interpolation_borrows_each_payload_and_retains_owner`、`retained_active_enum_case_borrow_formal_uses_same_live_root_and_ends_before_drop` | 原插值双入口与实际 Unit 同活根 Borrow formal 通过；不放开一般活动载荷、rematch 或跨作用域借用。 |

同一 ef51 树 workspace all-target Check EXIT 0，三 crate all-target strict Clippy（`-D warnings`）EXIT 101，
实际报 `invariant_outer.rs` 的 `nonminimal_bool`。后继 `60b8b4d90277b4369d27d3f50d82dbd0afa03fa9`
（tree `e398baa25f725ab22127452b264f63db54c1411f`）仅一处 +2/-2 等价布尔表达式修正：
否定 `is_some_and` 改为 `is_none_or`，独立静态复审确认 None、Some(None)、Some(Some) 判定及求值一致，
其余 9501 路径 mode/blob 相同。子树实际 workspace all-target Check、`lang-frontend` / `lang-codegen` /
`lang-cli` all-target strict Clippy 均 EXIT 0（`60b8-workspace-check-resume.log`、
`60b8-strict-clippy-resume.log`），首次中断的 Check 无终态，不计通过。12 项行为/结构证据仍归属 ef51，
未在等价 lint 子树重复运行。

以上仅核销 BR 同源 Map 字段具名投影 child 与 LP 单不变 outer + fresh carrier + 同源一元同步 Shared
共同尾部的此有界组合；历史 CB-01 9/9 与 N02 5/5 保持原树归属。所有权边界见
[E2 清单](../ownership-contracts/coverage-checklist.md)。尚非 PR/main 交付、实际 Project 路由、
全量语料、双宿主或 Compatibility/D10 退役证据。

**仍未完成核销（不要重复上述已经验证的窄片）**：

- E2：更一般的跨源合流、多根跨轮清理及超出本地已验 common-tail 窄片的外层 Borrow/peer/回调组合、宽松预绑定/回调来源（保持逃逸拒绝）；BR 的一般投影、跨源或后续借用组合和 FX-01 的实际扩展证据没有在上述批次核销。ABI-01 原有界直接调用见上表；更广 ABI 组合不随该历史证据核销。
- E3：本批可空 Range RHS when 与反序具名 Borrow 实际 Unit 邻控已过，不重复；可空 Range RHS 的二元对照、Range 端点 `?` 原错误/副作用顺序、其余两项历史具名 Value Unit 路由仍待确切树定向；上表 BR child 和 N02 的有界功能、Map Unit 来源检查已在各后继确切树实际通过，待最终交付；更一般 BR 投影与活动载荷组合未核销。
- V1 conformance 应按已启用 Spec → 原 probe/program → oracle → 实际去向核验；静态 75 条覆盖索引不是运行 route census，199 probe + 13 验收程序仍需最终固定树/双入口/适用双宿主完整证据。query_pipeline 的当前真实 Project route 未授权恢复观察桥，历史 Unit/Project 证据不能替代。
- 最终 E2/E3 清单的原样、扩展与 Spec 补漏应在最终合流后按改动交界定向验证，随后才能对剩余 Compatibility 消费者逐项核销并处理 SPEC-0341 退役；目前不得将整个 E2/E3、Compatibility 或所有平台门禁记为完成。


### 2026-12-24 · #980 容器变更方法与字段赋值交界（补漏，待验）

对账 main `ea21b0503` 与本地候选 `ff074f5cf`：`collection_swap.rs` 原测试源码一致。下列历史本机证据只属于 [#980](https://github.com/Halckon/Koven/pull/980) 的归档实施合同，不是本地新候选或最新完整主干的实测，也不证明实际 Project Refine 路由。

| 已有合同 | 复用现有双入口选择器（`native_cli::collection_swap`）及范围 |
| --- | --- |
| [SPEC-1295](../../docs/archive/specs/1295-inout-mutable-list-mutating-ops.md) | `inout_mutable_list_mutating_ops_work_on_both_entries`：Int 与带析构 Token 的 remove/insert/clear，归档 6/6。 |
| [SPEC-1296](../../docs/archive/specs/1296-mutable-list-field-mutating-ops.md) | `mutable_list_field_mutating_ops_work_on_both_entries`：var/inout/this/嵌套字段，同样保留原 MoveOnly 清理，归档 7/7。 |
| [SPEC-1297](../../docs/archive/specs/1297-mutable-list-field-add.md) | `mutable_list_field_add_works_on_both_entries`：普通及嵌套字段追加，带析构 Token 对照，归档 8/8。 |
| [SPEC-1298](../../docs/archive/specs/1298-inout-mutable-list-index-assignment.md) | `inout_mutable_list_index_and_compound_assignment_work_on_both_entries`：Int 与 Double 的元素赋值／复合赋值，归档 9/9。 |
| [SPEC-1299](../../docs/archive/specs/1299-container-field-index-assignment.md) | `container_field_index_and_compound_assignment_work_on_both_entries`：Array/MutableList 字段、this 及嵌套字段，归档 10/10。 |

**新增唯一组合（未运行）：** `nested_inout_list_mutation_completes_receiver_reads_before_activation_on_both_entries` 对照 SPEC-1296/1297，与 [Guide 10 两阶段借用](../../docs/guide/10-ownership-borrowing-drop.md#two-phase-borrows方法接收者两阶段借用) 和 [Guide 12 顺序容器](../../docs/guide/12-collections-destructuring.md) 组合。在 `inout Outer` 内同一稳定嵌套字段 `h.inner.xs` 先 `add(size)`，再 `insertAt(size, xs[0])`：`size` 为独立 Int 临时值，元素按 own 契约复制 Int；并无跨到外层变异调用的同根 Shared loan。第一次输出 `3,2`，第二次由调用方重新读取并输出 `4:7,8,2,7`，两个入口各以 0 退出且 stderr 空。既有 #980 用例与 frontend 两阶段借用负控不删除；不从普通 `swap`/常量实参的证据推定本组合已通过，不放开独占借用活跃期间读写或 `foo(&x, x.size)` 普通实参冲突。新组合只登记未验行为，编译、实际 Unit/Project Refine 路由与清理凭据均未知，不作为缺陷报告或 Compatibility 退役证据。

### 2026-12-24 · 本轮逐项核销与交付边界

**PR 与 main 分账：** [#988](https://github.com/Halckon/Koven/pull/988) 截至本次对账仍 open，head
`68747ae854a30f8b90e3ff316c9671af0b8f2f52`（基线 `ea21b0503c08d6a3306a70335b437698a735ad8e`）。
该确切候选 macOS 定向 18/18（workspace all-target Check、CG/CLI all-target strict Clippy（原有 `lang-codegen/loan-observation-test-support` feature、`-D warnings`）、16 个定向 selector，独立日志 `e23-pr988-review-68747ae8.po32yph_/01–18` EXIT 0）；
[F6](https://github.com/Halckon/Koven/actions/runs/51514381598) success，[Code CI](https://github.com/Halckon/Koven/actions/runs/51514381599) queued（未通过）。
对账时 main 已到 `dd0857c607ee82d727e030d5622e288f3a1a0bdd`；下列后继候选皆基于 #988 当时确切树，本地证据不等于最新 main 证据，不属于 #988 已推送内容。

**后继本地验收分树计数（均位于 `e23-next-23-f5de8a8e.ojj6uyav/`；每个日志是一个 gate 或 exact selector，并非用户功能数；下列本地 Check 为默认全工作区 all-target，strict Clippy 为原有 `lang-codegen/loan-observation-test-support` feature、FE/CG/CLI all-target `-D warnings`，不代表默认公开观察桥）：**

- `c008371ae39c1e52bcd4024c4888af37dcc1654e`（tree `18d572a2fc1e70b7bf2fff8e55664500205cef0b`）`run-c008371a/01–02` 两 gate EXIT 0；03–25 定向 **22/23**。唯一 03 EXIT 101 是 LP 前端 fixture 用全文件同名 `item` 选择时误把 `show(item: Guard)` 形参计入，原真实两臂原生、负控与旧邻控（04–06）均 EXIT 0。保留原失败日志。
- `3f4e0280344c0a4b1439d0822f8a0d3cff5d7c2b`（tree `45657bc56e7790c1e6b8c2c8940a8c2ef36e5502`）`run-3f4e0280/01–04` **4/4**：workspace all-target Check、strict Clippy、03 LP 唯一余项按 work 函数／实际 While／局部 NameMarker 与 initializer 重新核对成功；04 是 Grouped prefix 实际 gate 扩充诊断（普通路由仍 Compatibility），非功能迁移。22 个旧 selector 未为测试身份修正重复执行。
- `26acbf020af9ae53459374954859c8ca9a99b994`（tree `cbeb2008e710a56216796bc0ad1cc23061e6a663`）`run-26acbf02/01–16` **16/16**：前两项 workspace all-target Check、FE/CG/CLI all-target strict Clippy，后 14 项为 CB-01 修复及邻控、Unit 直接 ABI 与 Map 诊断控制；实际结果均 EXIT 0。不是全量或双宿主 CI。

| 清单条目 | 本轮实际证据、局部核销范围 | 余项 |
| --- | --- | --- |
| E2 LP-01 | c008 04–06 两不变 outer + 一 fresh carrier 的双入口自然落尾/continue、0/2/4、L0131 和旧单根；3f4 03 原代际、实际两退出边、独立 source/frame 与逆序 post-drop 已封存。本窄片本地核销。 | 更一般跨轮或额外 peer/借用/回调/return 组合未核销；不从原生输出推定 Project 路由。 |
| E2 BR-04 | c008 07–09 两层真实具名 Map 字段来源与 parent/child、实际同根借用回收及负控；20–21 原 Packet 投影 child Unit/双入口邻控。两者分别核销。 | 新嵌套 Map 的 child 是继承 String 的具名重借用，不等同任意深字段或 Packet 投影；一般跨源 / 任意形态未启用。 |
| E2 CF-01 | c008 24–25 三 authored source 的真实互补臂镜像：首 lexical owner `absent_arm=1`、两实际 typed sibling targets、唯一 sentinel 普通 return drop / host admission，以及双臂 Project 实际输出、L0131 再消费拒绝。 | 本窄片本地核销；第四 live owner、任意跨源 CFG 或 dependency/test 源不随之放开，不称 Project route census。 |
| E2 FX-01 | c008 12 `unrelated_type_error_revokes_grouped_borrow_handoff_and_transport_in_recovery`，同/兄弟文件 L0084 与健康 grouped Borrow 真凭据的 recovery 反证；错误路径不发布可供下游消费的成功凭据。 | 此窄片本地核销，不推定所有 indexed 恢复、任意错误或全 Unit 能力。 |
| E2/E3 CB-01 | c008 10–11 实际两调用点生命周期与捕获定位；26ac 03–05 FE 两站与旧 slot1/slot0，06–08 实际普通 Unit 两布局 Refine/SSA/LLVM，09–13 双入口两站输出与中间 L0135、旧 0/1/2 次、旧 callback-first 与 L0137 逃逸拒绝。首站 Shared formal/真实 view 各自退役→中间 print；末站新的 Int literal 临时 borrow 与真实 view 结束后才 drop 同一 selected 具体环境，根寿命直到原 suffix。本窄片本地核销。 | 仅 slot1 的两站同一非泛型同步 consumer；不放开存储、返回、逃逸、任意站点数或 ABI；原单站 slot0/1 仍独立。 |
| E3 N08 / V1 #980 | c008 17–19 Result scalar/临时 loan、实际 Refine 与错误负控；22 `nested_inout_list_mutation_completes_receiver_reads_before_activation_on_both_entries` 原新增 SPEC-1296/1297 组合真实双入口通过， 更新上节「未运行」状态；旧既有 Spec 不重复跑。 | 更一般独占重叠与整个 Spec 组合仍不能外推，当前只记录本地证据。 |
| D10 · Unit ABI | 26ac 14 `original_direct_unit_abi_reports_actual_route_and_argument_identity` 实际 **8 个函数/布局 route 观察**（entry fixture 2、entry/produce/ignore 6）均普通 Refine，真实源/formal/调用实体/SSA 验证与 LLVM；15 旧 unused Shared 闭合 Int 和负控仍通过。 | 此 Unit 直接 ABI 窄片核销，不等同 8 个测试或整个 ABI/退役，不删旧强制路径 oracle。 |
| D10 · Grouped / Map | c008 14–16 concat prefix 真实 FE receipt 与拒绝对照通过、原 grouped/plain 的 `work` 两布局实际 Compatibility；3f4 04 actual gate 诊断同样 Compatibility。c008 13 原 Map replacement/break 两布局 `UnsupportedNode`，无动态实例且仅见部分 `read` Compatibility；26ac 16 三控制 provider-direct-read/single-key-capture/distinct-local-environments × 两布局共 **6 个实际 Refine 观察**。 | Grouped 局部修复 `0f09ce75d3fa5c76cdc916e43c01efda6fcf502f` 与 `4d199d51dcabba316b1b5b35c96aa1e7669a3767` 静态待验，此处不记已迁移；Map 同槽替换待诊断，6 个控制不包含原 replacement。 |

**继续收口：** 上表只改明确发生的局部核销状态；其余上文原样／扩展清单与 V1 Spec 补漏仍按原契约逐项验证，不重跑已证实且未受影响的切片，也不将诊断通过作为实现通过。待 Grouped/Map 实际结果与后继主干变化对齐，后续合批才可请求 PR。全 Compatibility/D10 / SPEC-0341 仍需实际 route census（含生成函数和未归类项）、有效旧测试迁移、原样/扩展/Spec 补漏固定树及适用双入口和双宿主验收；不恢复未经授权的 Project route 观察桥，不以硬拒绝代替实现，不按 LOC 直接删除旧代码。

### 2026-12-24 · #988 已交付与后继验收更新

- 上一节 PR 状态为历史快照。[#988](https://github.com/Halckon/Koven/pull/988) 已合入 main `bccbf1596a7032f36df519f79274ecb827d0c66a`（原 head `68747ae854a30f8b90e3ff316c9671af0b8f2f52`）。原 F6 通过，Code CI 其余 Linux/macOS 作业通过；唯一 macOS Preview Independent Consumer [作业](https://github.com/Halckon/Koven/actions/runs/51514381599/job/159220015759) 取消，导致两个汇总门禁 failure。Fei 14:55 授权仅跳过这一取消项后合入，并非双平台全绿。合入后的 main [Code](https://github.com/Halckon/Koven/actions/runs/51531009403) / [F6](https://github.com/Halckon/Koven/actions/runs/51531009422) 初见均 in_progress，不计通过。
- 后继本地确切 `9d683657b286cbb398f0bc5679aa94ff74efed1b`（tree `5d082a18bc4ca841710a3903187a20d8bbf6dc07`），日志 `e23-next-23-f5de8a8e.ojj6uyav/run-9d683657/01–11`：Docs structural、workspace all-target Check、FE/CG/CLI all-target strict Clippy（同上 feature）三 gate EXIT 0；04–11 八次定向命令计 **9/10 测试**（11 含三个测试，04 一项失败）。不与前树累计为新增能力数，也非全量验收。
- Grouped：04 原 grouped/rooted 的 family gate 已准入，completed-partial 观察 work/main 为 Refine、consume 为 Compatibility；实际 SSA LoweringError InvalidModel 后停止，普通路由不可用，另一布局未完成。05 named/effectful prefix 拒绝邻控通过。这不是 Grouped 迁移完成。
- Map：06 原 replacement 在 memory/rooted 均观察 rebind gate 现有与新物理类型不同，body=false，选择 Compatibility，随后 UnsupportedNode（仅有部分 read Compatibility，dynamic instance unavailable）。这是首个已知 admission 缺口的诊断证据，非实现通过；旧六个邻控和原 replacement 仍分账。
- 已受影响的窄回归随树复验：07 N08 temporary call-return、08 CB-01 两同步站、09 N02 rematch、10 N02 caller-owned final verifier 均 1/1；11 nullable MoveOnly enum 3/3。未扩展已核销范围。
- 新本地 `f0988d6869390264a92535f214a489d89c1ad266`（tree `cfa772cb0f84791611633a8c660173a2987ec506`，与 54d 同树并已包含上述 main 合入）仍是后继候选，strict Map 同槽及 A2 待验，未归入上述 9/10；待真实本轮日志再核销。D10 全退役仍须完成真实 route census 与有效旧测试迁移，不因 #988 合入或局部诊断成功撤销 Compatibility。

### 2026-12-25 当前对账与历史本地验收

**确切主干与旧证据分账：** [#991](https://github.com/Halckon/Koven/pull/991) 已合入 e40f70ad1ec6599637ecd33e05cae3db30aef7ca（交付 head 558f77d0 的同一 tree ae66a598860e9ee5d138e456638eb5ef33eea824）；原 PR Code CI 终态 failure（macOS Preview Producer/Workspace Clippy 取消、Independent Consumer 跳过，Linux/F6 实际通过），未计双宿主全绿。此后 [#992](https://github.com/Halckon/Koven/pull/992) V1 batch26 已合入 127ac7f784cc437371824f0f7dd882f6d7856c58，tree 1b4d224667966ee44c0e9e31f2b57b8c269fdbdc；其父提交为 e40，现行 Guide v0.100。这里只记录已确认合入与源码边界，不声称本线新候选、最新主干 CI 或双宿主验收已经通过。

**旧 e40 基线本地历史验收：** 1797354f2a11f8cc14c87dc5fef183bf1872583f（tree 14134ddebe4268a0d2439f1e105ef21091eb584b），run-1797354f/01–16 十六条门禁/定向命令均 EXIT 0，包含 workspace all-target Check、strict FE/CG/CLI Clippy、fmt/diff/docs/行数，N09 两入口真实原生及负控、普通 Unit 两布局真实 gate、两项 route census 与其他六项定向原样。门禁数量不是功能数量；其中诊断成功不等于缺口迁移。

| 旧 e40 本地原样观察（1797354f） | 普通 Refine 观察 | 实发射生成 Refine 观察 | Compatibility / legacy / 剩余未分类 |
| --- | ---: | ---: | --- |
| 普通 rooted Unit：212 源码 case（153+5 SSA verified，46+8 前端拒绝） | 261 | 15 | 0 / 0 / 0 |
| canonical single-like graph：31 合法原样、1 L0150 负控 | 243（用户85、标准库158） | 22（用户6、标准库16） | 0 / 0 / 0 |
| canonical Project-like source/graph：同31原样、1 L0150负控 | 243（用户85、标准库158） | 22（用户6、标准库16） | 0 / 0 / 0 |

两个 canonical 布局合计 **530** 个已观察的 Refine 发射实例，普通 census 合计 **276**。计数是实际函数/布局观察，不是独立测试或功能数；生成 15/44 行均由实际成功 Refine 发射事件、源码根到真实函数及独立 FunctionId 入边核验，本地历史角色行不能重复累计。canonical 是加载真实标准库的 source graph，不是公开 Project 路由桥或实际 Project/native 全量运行。日志 SHA-256：普通 4a095435de438421be50792e2c27f6d1407f1a636294eefead6322bcff48f882；canonical cb66bc71ce141135b93061b1702fa6a9dd7a82578a5a823db96baeb727c6f429。上述 **旧树的有限观察** 不能转写为 127ac 新主干统计，也不能证明全局不存在 Compatibility。

| 余项 | 历史实际归属与下一步 |
| --- | --- |
| E2 CF-01 / E3 N09 | CF4、CF5 两镜像三实源码 Project 已在旧本地候选严格通过，Single/L0131 仍拒绝；179 的泛型 receiver borrowed Int 条件组合双入口 native 及 L0135 负控通过，普通 Unit 两布局实际 entry/subset/Refine/SSA/LLVM 通过。详见 [E2 当前对账](../ownership-contracts/coverage-checklist.md#2026-12-25-e2-当前对账)。最新 #992 改变 return/cleanup 交界，需当前确切树复验，不能以旧结果签收。 |
| E3 标准库六个源函数 / 已观测生成函数 | Text、trim、Net guard 的历史严格窄片通过后，179 已完成上述两项普查。其 Graph/Generated 观察的来源认证不等于任意 Project、标准库 API、Socket FD 或一般动态 Map。#992 上游变更后保留原证据和已验证源码，当前新树只做受影响验证。 |
| D10 邻接合法程序 | 179 同树 reverse value→key Break 实际两布局 Refine 且 prior-use 负控通过，dynamic-instance 仍 unproven；mixed Shared String literal If、未使用 borrowed Node + own Int、named short Borrow/Move 中间 effect、grouped computed scalar factory 均是原合法 Compatibility 对照，结构/物理诊断通过不是迁移通过。Shared/Node 窄修复后继为未验源码；named 与第四层原样按 #992 当前源/真实调用身份重新观察，factory 先查真实前端 loan 与发布的 CallReturn end，不按物理结果猜测凭据。 |
| D10 退役 / SPEC-0341 | [SPEC-1376](../../docs/archive/specs/1376-v1-n03-nullable-when-arms.md) 在 #992 已交付一般非空 when 视图：旧只写/先读再置空/工厂覆盖的专用识别删除。保留新的普通判空 lowering 与有效旧源码 oracle，不复活旧 fresh_guard、递归深度/DAG 证明或已退役模块。不删除仍有消费者的 Compatibility，共享设施与有效测试仍需逐项核销；当前树两项普查、实受影响定向、原生双入口与双宿主验收仍待实测。 |

以上本地旧 e40 成果与 #992 的已交付范围分别记录；当前合流尚未形成新的通过证据或 PR。没有任何依据宣称全 E2/E3/D10 已完成。

### 2026-12-25 · D10 冻结验收程序与真实 Project 路由缺口

#992 后本地确切候选 `9bf3866318ea729770c2c006f9f1725d2104a66f`（tree `bef2d1e7f33d58ec9663746bc6de71894f1fc312`）普通 Unit、canonical 两项实际普查均 EXIT 0；不是当前主干的直接实测，也不是后继 `e398ab7a` 的实测。下表为冻结 13 个原样验收程序的真实发射实例，不是 13 次 native 或 Project 路由验收。`+` 后为以真实生成事件、源码根、FunctionId 入边核验的生成 Refine 实例，非按角色推定。canonical 数字为每个布局分别观察到的相同计数，含被调用的标准库实例；对应两图都经 SSA、LLVM 核验。普通、canonical 合计的 observed Compatibility、legacy、剩余未分类均为 0。

| 冻结程序 | 9bf 实际 Unit / canonical 图 Refine 实例 | 原样公开 Project 行为历史证据 | 当前真实 Project 同对象 route + 输出 |
| --- | --- | --- | --- |
| `config_parse` | canonical basic 12 | d899 双入口精确 stdout | 未核验 |
| `dag_refcount` | ordinary 6 | c073 历史双宿主全量 | 未核验 |
| `enum_resource_custody` | canonical prepared-resource 4 | d899 双入口精确 stdout | 未核验 |
| `expr_eval` | canonical basic 13 | d899 双入口精确 stdout | 未核验 |
| `linked_stack` | ordinary 10 | c073 历史双宿主全量；原样双入口定向历史验收 | 未核验 |
| `net_listener_lifecycle` | canonical basic 26+1 | d899 双入口精确 stdout | 未核验 |
| `query_pipeline` | ordinary 9+3 | c073 历史双宿主全量；d44 历史实际 Project 精确输出 | 未核验（历史 9 Refine、3 生成未分类） |
| `raii_state_machine` | ordinary 5 | c073 历史双宿主全量 | 未核验 |
| `text_log_summary` | canonical constant 19+4 | d899 双入口精确 stdout | 未核验 |
| `text_pipeline_v2` | canonical basic 30+5 | d899 双入口精确 stdout | 未核验 |
| `varint_codec` | canonical basic 8 | d899 双入口精确 stdout | 未核验 |
| `word_count` | ordinary 2 | c073 历史双宿主全量 | 未核验 |
| `worker_pipeline` | canonical basic 4+3 | d899 双入口精确 stdout | 未核验 |

证据分账：`9bf38663` ordinary / canonical 日志 SHA-256 分别为 `55c53a89109b30827d190920802854fc1a360ff7f46ee127520440ff9819f6b8` / `fd0fedc6dac705c2d5f95713c5077b662ea6770eefd2b5907c2a230a209e1406`。上述 d899693e 历史公开回归的 8 个程序均由同一 Darwin arm64 CLI（SHA-256 `95a019e396d85c5f1204c6b7d45549adef05f56ec4854ba4d4b472694fa11ae7`）运行冻结源码及 `package app` 前置头变换、`--project project.toml --entry app.main`，原始 stdout、stderr、状态与源码哈希相互绑定；不含路由发射记录。c073 的 13/13 双宿主历史全量是历史行为验收，不是当前树。历史 `250f7324` #938 两种双文件变体曾认证实际 Refine、同一发射/发布/链接对象及输出，非冻结 13；`d44eb19c` 的 `query_pipeline` 历史同对象部分证据不能补齐生成实例或当前树。旧观察桥没有交付当前源码，不恢复未经授权的接口。现有普通/标准库 canonical graph 使用真实源和路由观察，但没有经过 CLI Project manifest/entry 真实入口，也不产生链接对象，不能与另一次 stdout 合并成同对象见证。

同树 `9bf38663` 最新定向 named 中间调用、原 owner 短借用后消费及 owning-call 结果返回三项各 1/1；Factory grouped computed scalar 的诊断实际通过但仍 Compatibility，held sibling 测试断言失败，C1 原样诊断仍 deferred（不是产品实现通过）。后继 `e398ab7a` 已合流 Factory 凭据窄修复及 held/C1 诊断修正，本段记录时它们仍待该确切树的真实验证，不将旧诊断结果计为新功能核销。

**下一步建议（待独立评审与明确授权，未实现）：** 真实 Project 同对象 route 证据应使用现存 `project_build::emit_project_object` / `prepare_project_unit`、`unit_build::emit_unit_object` 与生产共用 native program/plan、原子对象发射。仅在测试构建启用最小跨 crate 观察，把现有每函数成功发射事件（来源、FunctionId、生成实例归类、实际路由）与一次真实 `app.main` manifest/entry、同一原子发布对象的内容哈希、链接输入和执行输出绑定；禁止再 lower 一次、强制路由、默认公开模式或按名称推断。如果确切最终树的同对象证据已经存在且输入与影响边界一致，直接复用，无需重复 stdout。尚无同树证据的合法程序才入待补账；未获新观察授权仍记未知，不以普通/仿真 Project 图代替。只有真实同对象路由、有效旧共享消费者/拒绝 oracle、最终固定树两入口及适用双宿主完整验收逐项成立，才可关闭 D10/SPEC-0341 或删除剩余 Compatibility。

### 2026-12-26 · Factory 凭据收口与 held owner 实测

| 本地确切候选与实测 | 已观察结果（不是新增功能计数） | 剩余边界 |
| --- | --- | --- |
| `2015a8ed99619f38ba384d55bb0f7aebd128898b`（tree `a66a31bcd04d7720dc585edfb5f54a78851d2688`），12/12 项 EXIT 0 | strict FE/CG Clippy、fmt/diff/行数，C1 原始 planner 定向、computed scalar 两项 FE、两项普查、held 基线与 Factory 两项；Factory 原始 `make((0 + 0))` 两普通 Unit 布局实际 Refine/SSA/LLVM、真实调用参数 Shared loan 与原 CallReturn 凭据；实际 scalar end 6 < provider end 18 < owner drop 19（各布局均核实指令归属及正常耗尽）；旧 grouped 正负对照随实际规则更新通过。 | 这是 computed scalar 借用实参正常调用退出的有界 FE 凭据与下游依据，错来源仍拒绝；不外推任意 factory、loan 或退出组合。held sibling 在本树仍实际 Compatibility（两布局原物理清理均通过）；C1 原诊断成功但实际仍 deferred。 |
| `2cbf9adf00dd0d9c45a2a925c72bdce98aa2c360`（tree `72368a2e4a3e2b39e70f9b00e497c1879f9b3148`），8/9 项 EXIT 0 | workspace all-target Check、strict CG Clippy、fmt/diff/行数、两项普查及 `ordinary_shadowed_var_reassignment_updates_outer_debug_local` 通过。新 held 原样 rooted=false 的真实普通 Refine 完成事件、SSA/LLVM 与全部 entry/subset gates 已确认；独立定向 native/routing 原样、精确输出与合法 in-loop held 额外使用的 Compatibility 负控通过。 | held 严格双布局物理 oracle 在第一布局的 debug local 唯一来源断言（shadowed_debug.rs:425）失败（EXIT 101），尚未到该测试物理清理或第二布局；不能将其旧 Compatibility 物理记录计到新 Refine。只允许独立 literal String 一次 Shared print + 精确正常 provider 耗尽，后继修正测试身份并实测前不核销 held。 |

`2cbf9adf` 实际普通 census：261 ordinary Refine + 15 真实生成 Refine；两个 canonical 布局各 243 ordinary（用户85 / 标准库158）+22 真实生成（用户6 / 标准库16），合计 486+44。observed Compatibility / legacy / 剩余未分类均为 0，合法及拒绝 case 分布保持既有基线。证据 SHA-256 ordinary `1eaf5c23e4f14bc349136d01e6a726ed98d0161dc215ca6f192ecb19cd1458c3`、canonical `a58be8eab17a4d29be14628a582310e4cc56985f80c7b08a4e918b10238611de`。此处不与 9bf/179 历史计数累加，不从有限普查推定全部扩展邻控或实际 CLI Project 路由。

C1 原始两层判空内分支消费仍为真实前端 ResourceLifetime deferred；`2015a8ed` 捕获未发布 planner 状态，参阅 [E2 当前对账](../ownership-contracts/coverage-checklist.md#2026-12-25-e2-当前对账)。该局部合同的独立本地 draft `7b93675b` 经独立 FE/CG 复审，2026-12-26 04:26 SGT 用户明确批准为 [SPEC-1408](../../docs/specs/active/1408-c1-nullable-lexical-resource.md)；本段原始实测仍是 deferred，批准后的实现及交付尚未完成。Factory 与 C1 实测原始日志 SHA-256 分别为 `20f1107fb2961159d7e45401e547a06d4f5a9cbd4f9ca0a9cd118e6e16250474` 与 `1fb5796bd21a74dc5c9c15056723c0a7e7439026010f225c67df10b97ea12543`；held 严格失败与 native/routing 通过日志分别为 `6e7ffe8d99decd0b83b8c4297aea04b5d1e55c5d571175fecdd2c970cc4bdd44` / `b2e8953b1551f48ef6f41f247d30028d37eaba0bf6b4ec93541ca4a2e4deeb01`。

上述均为 #992 后的本地确切树，不是 main 或 PR 交付，也没有新的 13 个真实 Project 同对象 routes + stdout 全量证据。前节的 13 项仍为未核验，观察桥候选未经新的明确授权不恢复；D10/SPEC-0341 及其剩余 Compatibility 不得据此整体关闭。

#### Held owner 有界补齐的最终定向实测

`2c9c5a5e4181e6c1e53373097fa0520ca42b533c`（tree `b6469b9d6a926ce4ae9072e25723ddee50b980c9`）实际 **4/4 EXIT 0**：strict CG Clippy、fmt、diff-check、`original_shadowed_loop_with_live_held_owner_reports_actual_route_and_cleanup`。严格测试在两种布局均完成原样 `f` 的真实普通 Refine（F0，Source0，span10..272；entry 与全部实际 subset gates true）、SSA/LLVM、词法 debug 身份及真实 scalar producer/return、provider cursor 与实际耗尽清理。实际 Shared Loan0 的 Read 及三处 checked Add 结果 V48/V58/V62 认证至真实正常返回 V44；真实回边 Add RHS V42 通过所有实际前驱列追溯至同源 preheader Constant1 V54（span82..213），不把传输列当作根。实际正常耗尽事件 i17、18、20、21、22、23 依次对应 provider End/drop、held Borrow/print/End/drop，各事件的实体、根、来源及路径独立核验，不靠数字 ID 作规则。日志 SHA-256 `d20ac306e0b88427665ca96751802477e95a7b9eabc860bb8958552fc34aaec3`；本轮日志清单 SHA-256 `1aae9ccdd5e98f94cff8cac826f6f315fff5931b85bf18300394ef07c21e82c4`。

前述 `2cbf9adf` 的 strict debug 断言失败、后继 `41235631c` 的 provider step 直取指令结果断言失败均为历史真实失败，已由测试身份与实际传输证明修正；生产行为没有再改动，`2cbf9adf` 的两项 census、独立 native/routing 正负对照和固定树门禁证据仍归原树，不重复累计为 2c9c 的测试条数。当前 **held 有界切片本地核销**：一个独立 literal String owner 只在正常 literal Array 耗尽后进行一次已认证 Shared 输出并退役；循环内额外 held 使用仍作为合法 Compatibility 负控，任意 live sibling/嵌套/多根/跳转并未开放。不将此窄片推定为一般所有权或全局 Compatibility 退役。

C1 历史原始实测为前端 deferred，现已据批准的 [SPEC-1408](../../docs/specs/active/1408-c1-nullable-lexical-resource.md) 完成本地窄片：`9ce3f7601994905bc0c37221454927e00a7e89a2`（tree `c663fa0756e5073f2d67a326d057f81912435d7b`）实际12/13，唯一 FE 负例 L0084，后继 `fe13d5931232e684a595462f6f625ba61e7fa244`（tree `3770d40124476a2795422bca9b6c636da98179fa`）只修负例字符串插值、实际 FE 1/1；原样两布局 sealed FE 与真实 Refine/SSA/LLVM、实际两级同型 carrier 及唯一词法 Drop，两公开入口四路径输出、旧两例 deferred 与 L0131 均有各自确切树证据（SPEC-1408 §7 列日志 SHA）。此窄项局部核销，不称后树完整重跑、一般条件资源或 D10 退役；当前 13 个真实 Project 同对象 route + 输出仍待补证。上述均为本地候选，当前未交付新 PR 或 main，D10/SPEC-0341 其余真实消费者及最终双入口、适用双宿主验收继续按清单核销。

### 2026-12-26 · D10 旧强制 oracle 的普通路由对账（#993 后本地候选）

官方 main 仍为 `127ac7f784cc437371824f0f7dd882f6d7856c58`；以下是从 #993 初始 head `5f4181c1` 分出的**未推送本地候选**，不是 #993 后续 head 或主干的实测。25 个文件 / 43 个 `with_per_family_lowering(` 字面实际调用点为原头的 test-only 计数，不是生产 fallback 数量、独立测试数或可直接删除的代码。以下补充原样普通入口证据，原强制 oracle 与故障注入仍完整保留，未删除旧测试。

| 确切本地树 / 实测 | 来源及实际结果 |
|---|---|
| `4aaa1ec8cc28705c2ae6330c565e576cb0efb2e8`（tree `bfee78b7f43843246c432fecb1ccfc30645c16b6`），2/2 EXIT 0 | 文档及 pending Copyable 实参前缀快照原样：原双文件 Rooted constant Unit（SourceId1）与 q-only MemoryDocument Unit（SourceId0）均 Refine，实际 F1、源 span81..227，loop 前 seed V10 与活列 V4/更新 V12 独立，真实 call 实参0 取快照而不误读后续更新。测试日志 SHA-256 `99333575ac0e3fb17c614b7cc73ebe08e236fbf0eed361ca64c9fb9f0a09e12b`。 |
| `158c2ace089c2a4b50a0d9bbd1020eea47a572d8`（tree `622478e1a11b561ac1aee817627eea99466ca056`），3/4 EXIT 0 | 跨文件 value If 固定 p/q SourceId 的原顺序与反转 Rooted source-input 顺序两种实际函数 F2/F1/F0 均 Refine 且源选择与确定性核验；inout 根短 loan 原两布局 F1/F0 Refine、真实清理通过；nested Continue 两布局实际 F0、Source0 span10..151、inner header B4/Continue 真实背边 B8、inner exit B7/outer exit B3，真实控制/传输核验通过。原 value-class field 失败 EXIT101，第一布局 UnsupportedNode、Source0 span174..189（`holder.resource`），另已完成的 helper `inspect` 实际 Compatibility，未到第二布局。日志分别 SHA-256 `3e0c70c17a2d7c8a89e704e696bc742174c7791a2b3f8ecac82f24b2365a9783`、`960a29e65dbad6751785e9c7bebe61c8ed93017af5d583f795cf3e8857d1b376`、`27400391984f0346fccd7b8cc29da05a4c583e85d811994b77c6996afcffb19a`；失败 `a7255748dae8145197ccac8c45f5ba1e81d2cdf938033b69698fbc631249f912`。 |
| `9b3c170ad7f452d9c53e4c5525cccdd0dc58737f`（tree `58cc489aff1a2818b14136e7c35c307615c98b74`），2/2 诊断实际 EXIT 0 | 原 value-class caller 两布局 entry/signature=true、body/accepted=false，后续各 gate 未访问，真实 Compatibility 尝试仍 UnsupportedNode；独立 helper only 两布局实际 Compatibility，signature/body=true、family=false，其余 gate 已访问且 true。诊断通过不等于原程序已迁移。日志 SHA-256 `448dd3ee8456af99fbd915b555a0575cd3a07377d90036d89d7b62f05db1f1c8` / `3557a7c677d4964cd3801114f1816cdc407f630dae2741db4184a7a07dd02eaa`。 |
| `ebff61909ccdee3f31d51aeea118b817575b19e9`（tree `184fdf72091bf4e5babffeb8422be66d3662353e`），**7/7 EXIT 0** | CG Check、strict CG Clippy、原 value-class field、独立 empty borrowed helper、Shared Move L0133 负控、两个字段仍不在窄 route 准入及 exact field index sibling/source 隔离，共七项。两布局真实 caller F1 Source0 span115..192、helper F0 Source0 span74..114 均 Refine，原 projection 的真实 Shared loan、实际路径/root cleanup、SSA/LLVM 均核验；独立 helper entry/signature/body/accepted/loop/temporary/drops/family 全 true、实际 boundary accepted。两修复限于已认证单字段拥有型 value class 的实际调用路径及具体空 Shared class helper，不推定任意投影、aggregate、receiver 或 escaping borrow，也没有新 native 或真实 Project 同对象 route 证据。通过日志 SHA-256：field `1bc1bbef695bf4a5abf8eda93317cbfe1a207be1dcfe85bec84df8127f079a6f`，helper `e978ec0479b9e45a0cbc1d07f57769a9763589712b798c26253756f93f2481f8`；本轮日志清单 `9e406b7107b536fbbfd4363b37d10c6361388e97a091decb29fc30bfa1f7a6f8`。 |

本段只核销上述有界普通 Unit 实测，旧强制测试尚未删除；先前价值字段失败与真实 gate 诊断保留归属原树，不将同源重测累计为新能力。其余真实源、最终全量及双入口/双宿主验收、13 个实际 Project 同对象 route 与输出仍按原清单核对；D10/SPEC-0341 未关闭。

#### 原样 generic nullable container、z20 与 212 项严格范围普查

本地 `1c69cdf1096ae5fc9f8d1d799397680c95f8c1cf`（tree `fdaa9e6186124928299ac82a8adf051c81784f92`）实际 **3/3 EXIT 0**。官方 main 仍为 `127ac7f7`，#993 后续审阅 head `e0cb17c7` 为独立交付线；本树未推送，以下证据不能归给 #993/main。

- SPEC-0276 原 p/q generic nullable Int 的 Array/List/MutableList 三组：每组原普通 Rooted Unit 真实 caller F1 Source1 span22..137、worker F0 Source0 span26..348/346/360，六个真实函数均 Refine；typed 真实 Int specialization、原 absent/present 的不同实际初始化值、同源 owning formal、空容器种类/元素/int length 回传及真实 CFG presence 两输入真值表，SSA/LLVM 通过。反事实真值表遍历实际边与 producer，不是执行 native；历史原强制 native oracle 仍保留。日志 SHA-256 `13cf8d02292c4ca3a58198bb7d7fc3810896f95ae0c8d9fb0b748a8ca44f960e`。
- 原 z20 canonical Result 丢弃：真实 single-like graph 与 Project-like source/graph 各在用户 SourceId0 原 call span77..89 /89..101 报 types:L0171，认证真实 call SourceUnit17 Expression5、canonical Result Declaration116 Source2；两图均未进入 lowering。不是实际 CLI Project 路由，也不是把 raw 图缺标准库的 L0080 误记成语义拒绝通过。日志 SHA-256 `da64c13fbf27028eff57c80f5070810b282cb0a3b18bcc5f653e413af364f1a4`。
- 新 test-only 范围清单 `conformance/ordinary-unit-census.tsv` 有固定 199 probes +13 programs 共212行，实际每份源精确匹配预期语义/source SHA 与本轮 raw 观察，失败必须核对实际 Error 来源、phase/诊断码；不是修改既有 expectations 或重新定义语言合同。严格账实五类为 canonical compile_fail2、run_ok29；prepared run_ok2；raw compile_fail22、run_ok153、runtime_abort4（共212）。raw 范围的 157 个合法例真实 SSA verified，22 个负例真实同源阶段/错误诊断；canonical z05 在缺标准库的 raw 图下仍 SSA verified（不算合法 conformance 通过），z20 raw 为 names:L0080（真实 canonical L0171 如上）。29 个 canonical 合法案例及2个 prepared 合法案例仍是 raw scope 的实际前端拒绝或 prepared-unavailable，不是 native/实际 Project 缺陷。总观察 158 SSA verified /54 frontend rejected（probes 153/46、programs 5/8）；261 直接 source Refine（229+32）与15 真生成 Refine（12+3，实际成功 emission/FunctionId/来源与 incoming 认证），共276 个观察实例，最终剩余未归类0、观察到 Compatibility/legacy0，不能从有限 raw census 断言全部实例或所有原样成功。日志 SHA-256 `9087f96d37992a2488d13354b92f7bfd3d815be4dde3ad0cfb63895d34a9cf0c`；本轮三项日志清单 SHA-256 `4a3624ba7ef6c7a3333fdbd8ef872aa6ce18b457b78c38c482e555f7f788a146`。

此次 ordinary census 是有源码范围门禁的 raw SSA 验证/发射观察，不是 canonical 全量或实际 Project/native/runtime-abort 运行验收；之前 canonical 全量/原样公开行为仍仅归原确切树，不重复累计。冻结13个真实 Project 同对象 route+输出尚未知；原强制测试及有效拒绝仍保留，D10/SPEC-0341 不关闭。

#### 原 operand bypass 与 method receiver prefix 提前退出实测

从 4d6bb614 本地账本延续的独立 D10 候选，未并入 #993 后续审阅 head `e0cb17c7` 或官方 main `127ac7f7`。保留原强制 oracle 与所有既有受影响控制，未删除测试或改变生产逻辑。

| 确切树 / 实测 | 实际 scope 与证据 |
|---|---|
| `496223212d2b6c5c38dd5317591eb503e606c38c`（tree `b65261a246d7b40211a84643ea25c5985bcd2255`），1/2 EXIT 0 | 原 operand-bypass 两种 MemoryDocument / Rooted 布局的完整 main 普通 Unit 均成功 lowering/SSA/LLVM；其中原 exitsBeforeBypass worker F9 Source0 span837..1003 实际 Refine，严格认证短路、return、print 相对及实际执行次序与 SSA/LLVM；不是 native 运行。原 method receiver prefix 第一布局已实际 Refine 的 F2/F1/F0，但严格 oracle 未计及实际额外指令，EXIT101，未执行第二布局。日志 SHA-256 `5d9a24041ee0c7d5b1a90b61a058bc363071ec279b46f10e39c64bafa9eefc09` / `e3df561d714ee0a1fa84ba4708e420703b10007ccd1d301923083b4dabb016b3`；日志清单 `769840284986173ff8ecc56fff387a8e69df392a5d5d8275df1349675f19cb41`。 |
| `3fa64c9d1d1d082516d75e69fdf4cf6d0888d674`（tree `5302b426d17b0f6a06583a082bd7e5ea8bd16223`），1/1 诊断 EXIT 0 | 两布局真实 legacyChoose worker F1 的五条操作：DirectCall(F0)、对实际返回 Copyable Int 的 RootPlace、Shared BorrowBegin、Constant7、同 loan BorrowEnd，再早退；receiverPrefix F0 七条实际操作：StringLiteral、RootPlace、Shared BorrowBegin、PrintString、同 loan BorrowEnd、同 owner Drop、Constant1。实际 source/owner/loan/return 和 operation 观察，不以诊断通过代替 strict 控制。日志 SHA-256 `ae7033d082afc02c94170ecf511d263a20541f22169844de0839eaff5d0f9193`；日志清单 `d6674f21516a6fb81d0a9a8bde27c662e798d5f41c047fbd2de41d3bcddfa1b7`。 |
| `edbd78916c076208795ad113f434980087cb7276`（tree `df9dd2b0a7e3374f8133d8a7b7062c96d9a820bc`），1/1 strict EXIT 0 | 测试-only 完整物理序列修正实际通过：两布局选用确切原 legacy entry F2 Source0 span552..647，实际 legacyChoose F1 span458..551、receiverPrefix F0 span143..209 均 Refine、SSA/LLVM；认证先行 Copyable Int root/Shared loan 精确闭合于返回、prefix literal owner 的打印及退役，实际外层调用 receiver 前缀与控制身份以及后续 argument、dispatch 跳过，不把合法短借用误判为无关副作用。这里仅认证原样选定 entry/worker/prefix，不将其计作整个 fixture 的 main 路由或原生运行。日志 SHA-256 `aafcafaa5b9a8b199a916d8a49bdf12fc05ca81b0fba5eeb0b2046f1ba73a067`；日志清单 `633117869605af2bd5cc65eeef32820151c2113b513cad83b7c4b954790255d5`。 |

原 operand 正例的一次实际通过仍归 4962 的原样不变测试；receiver 后继是同一物理控制测试修正，不能累计作独立能力或暗示整个 edbd 重新运行。未新增 actual Project 同对象 route/输出或 native 证据；冻结13项目仍未核验，旧 forced 见证保留，D10/SPEC-0341 未关闭。

### 2026-12-26 · 冻结 13 个原样程序的真实 Project 同对象路由与原生验收

本节更新前述冻结 13 项的未知态：**仅本地确切候选 `11f67ccd6eae544a7785be66fb3c661d0980b506`（tree `9e424e989af324e9b7cc0997a2b886d60212830c`）已实际 13/13 通过同对象真实 Project route + native 输出**。官方 main `127ac7f7`、已发布 #993 `e0cb17c7` 为独立树，本候选未交付新 PR 或 main。默认关闭的 `project-route-observation-test-support` 只供测试作用域；不是公开模式，也未改变生产准入。

前树 `420630851adb6feb96d377b3dcc5338dd9db89a0` feature Check EXIT0，strict feature Clippy 因 CG nonminimal_bool EXIT101，后继 `153120cfaa0c20ee34d94a56ffc21e345320c38b` 因 CLI 同类 lint EXIT101；`11f67ccd` 的两处等价 fail-closed lint 修正后，strict feature Clippy、三项作用域拒绝/异常清理控制、query/enum 两个真实入口 **6/6 EXIT0**，再于同树一次实际完成其余11项 **EXIT0**，没有重跑前两项。前 Check SHA-256 `1b9ce3c1aee9b2d06ddab3ae108ef595d79788204ce0b84ff0b08a091fb16a90`；两历史失败 `c44fa6f1f0fab1a4d1b3f5e058e70a903f1eeb5ed8f06deebf6d89ad91a618a5` / `0469c6f00424eac7f50b2fd69db379e6a8d06cf8574632d446d12d6700f6365a`。第一轮真实结果清单 `619106927293273e18bc905d62fd021b89f211e65a2d40cfb65c904ef2dbf8a7`（query 日志 `a3b0023fc1d3c4387e581efcd74188021dbc3e549cfb5637ae5a6b7d19a46ec6`，enum 日志 `b65ac6a3a44c53b2ec5877887548d9a04cfba909de62370a000cfc07482204ff`）；其余11项日志 `88afc8dae75470df8e0d03a691676b4579948ff9290d8c9afbb5d5e960215a65`、清单 `27b4d3ae53f496543bde79d8c7ccfc9538057b8aa670b1878cf70772bdcaee3c`。

实际每个冻结源码、stdout 及真实编译器源登记与原预期一致：从原 `main.ko` 加精确 `package app\n`（12字节）写入 `src/app/main.ko`，实际 manifest/真实 `--project ... --entry app.main`，一次现有原生对象发射（非重放 lowering）；认证代码生成完整函数清单、实际 source-qualified route 与物理 FunctionId、生成实例真实入边；同一实际 SSA/LLVM 生成及原子对象发布、链接输入、stage/final executable 实际 device+inode+全部字节逐一匹配，再实际运行最终可执行文件，exit0、stdout 与预期逐字节一致、stderr 空。下表日志所见 ID 是本次运行实体身份，不是可跨机比较的固定常量；源码/输出 SHA-256 为原冻结输入/预期文件的独立字节对账（项目头前置变换按上述实测）。

| 原样程序 | 实际 host / Refine 实例数 | 原源码 SHA-256 / 预期输出 SHA-256 | 实际对象→执行文件 (device:inode, bytes) / stdout bytes |
|---|---|---|---|
| `query_pipeline` | Basic / 12 | `fc533fb269521c8c20ee05f9112875d26e3e8af210f15df401f1c3a612f79847` / `01b65b813379a259e5cdaa5b780c83622d78c9aea204d190603683567cd3fbc4` | 16777230:1254364088, 47744 → 16777230:1254364089, 54440 / 149 |
| `enum_resource_custody` | PreparedResource / 4 | `a1e2d5bdffff308570bda0ce6bf46bea1551c89d0c2e3a718a76f5d375f43121` / `5d8b738e0392774c1c6c018f1b477d5202b442804bab0bb70a56f01db07b0b44` | 16777230:1254364123, 21872 → 16777230:1254364124, 35928 / 90 |
| `config_parse` | Basic / 12 | `dc1410aa94f4bb8b76682710241a74a70a34f950dd9b6f4b1016b32b11252816` / `4fff2827a336c190aa7d862a09ec9ecdbe58349b61463ef16bdd5c36aaa14e17` | 16777230:1254364220, 48616 → 16777230:1254364221, 53336 / 190 |
| `dag_refcount` | Basic / 6 | `1208cc036e917cded51c91f4258c81abf626dee0761a592fb23756944c5f564a` / `599c8f2d5fce3bd533a106d830105aafa957c577e446af5bab89cdeb135591a1` | 16777230:1254364247, 28840 → 16777230:1254364248, 36168 / 199 |
| `expr_eval` | Basic / 13 | `4e21f2c3832f6d793fc6aa9be1afaab8a3136bc11eeeab285699c49f32be18a6` / `c9530ec173624a9c9d229b8e219e089412bef9da707ac12b4929bbf310a28b79` | 16777230:1254364269, 51192 → 16777230:1254364272, 53528 / 174 |
| `linked_stack` | Basic / 10 | `603171c6bf1e677d4c748b1e60144dee36453b0b9da5b28ff8280d0fba4cfd13` / `bebcbde32ea8dd5a716c5e26cacefdc85a2642c8b822c9076e88ca8fb4057c17` | 16777230:1254364293, 42904 → 16777230:1254364294, 52888 / 242 |
| `net_listener_lifecycle` | Basic / 27 | `d8667b3ca068536ff694360f885dfcd0e7084c814ca8057910a9a8fc3286300f` / `3b2cb07647b1e2f7a02f83141b6358c931c9edc022cd8ccf8cb51a6006fcff5f` | 16777230:1254364316, 143864 → 16777230:1254364317, 125544 / 13 |
| `raii_state_machine` | Basic / 5 | `034389765de013a6cc45c18cca45eebfd002bf50765a4989d462c4415e4de718` / `0de6a3667bc60c77d3aa2afac93e4daa1562589c8194037a9c294708b57979c7` | 16777230:1254364339, 30496 → 16777230:1254364340, 35560 / 369 |
| `text_log_summary` | Constant / 23 | `875aacbb16e75339af9e72e885aca9b2f45507e632dba01ee94301c8f5bc7ef6` / `4f37dae2bb06c8bc691b7fbba0c4f60d21439a42e80e2c7388de4fe5947156f2` | 16777230:1254364363, 94728 → 16777230:1254364364, 72264 / 179 |
| `text_pipeline_v2` | Basic / 35 | `0bf18712ee77adc51398ed87cd1b0bbd90f3f896d5045dcbbf500ff98aaa01e5` / `726e7c354874141affe07d037bc450912e8cfcd643641fac94d5624f1e8cac21` | 16777230:1254364385, 96728 → 16777230:1254364386, 89800 / 15 |
| `varint_codec` | Basic / 8 | `d12cc3b0618a9bf784ec6cf8d56f78c660c32e1d96f6e791603981a3cabab1f7` / `7566e6b5cdb3d9c3d8bf557eebf03baa72211ef889beba1b8c4d6d070eece571` | 16777230:1254364407, 48416 → 16777230:1254364408, 52472 / 375 |
| `word_count` | Basic / 2 | `e0acd2673ee5ce051246067fb593f7fd4bb6da759aa60ccd0e031629149fb5de` / `3b1a26f04983fb6bb189548492f1e9e766ed3de2b03f2a658e4f7a3f1c780adc` | 16777230:1254364429, 43368 → 16777230:1254364430, 51464 / 187 |
| `worker_pipeline` | Basic / 7 | `cbd5853a46531eeb34ffd6e9550aa7aab55836d4d0ad1d4fe2daeb220ffde16c` / `18fa33adfbb2c36d27943d255e200127ab578e71730e4692d5dd59b30014d2a7` | 16777230:1254364451, 36256 → 16777230:1254364452, 54232 / 110 |

合计 **164 个真实已完成且分类 Refine 实例**：143 Ordinary、5 deinit、14 PlannedThunk、1 DirectBorrowedWorker、1 DirectBorrowedThunk；92 个用户源、72 个实际标准库源来源实例。实际观察 Compatibility、legacy、最终未分类均为0；这是有限 13 个程序的真实 Project 观察，不与此前 ordinary/canonical 图计数累加，也不推定所有合法程序或运行期路径。query 的故障对照是 reducer 中明确省略已生成行/伪造错误 incoming/替换为 synthetic Compatibility 的独立负控，只证明分类器能失效关闭或正确分类，尚非真实生产 fallback detector 的正反实测；实际 fallback 对照另验。

这里核销原先整个冻结13程序真实 Project 同对象路由/输出的证据缺口，非 D10/SPEC-0341 整体退役：尚须实际 fallback 对照、生产旧消费者和强制测试迁移、其他原样及扩展合法组合、最终固定树双入口/适用双宿主全量验收。本观察不开启默认用户功能，不替代 ASan/LSan、严格 Linux FD 或其他 Socket 线；P1 LP/CF/BR/CB 的新组合拒绝尚待独立根因及测试，不随此结果放开。

#### 冻结 13 之外的真实 Compatibility 检测控制（独立分母）

本地 `0e70416a6dc294ec892e3a8a83c99ee6760345a1`（tree `2beb048f333305f268e438678361fbcd8407c0fa`，与上节账本同源于 `11f67ccd`）实际 1/1 EXIT 0。恢复原 `ordinary_shadowed_var_reassignment_updates_outer_debug_local` 中既有合法 `shared_inside` 负控（held String 在 loop 内和耗尽后各一次 Shared 输出），只加正常 Project 打包前置头（原文333字节 SHA-256 `1ad82d6b3438f313e4668c8111f08c8a68d6cfebf30daf008c4e0939612904e1`；打包345字节 `b9842b3d33a48ec31967c3a63d9b038d8b812e9534dd657541179dc43bbc4fe8`），实际 Basic host、`app.main`。真实发射普通 F0（SourceId0 span12..300，SourceUnit17 Declaration331）分类 Compatibility，F1（span301..345，Declaration332）分类 Refine；真实 incoming F1→F0 调用源 span335..340，0 legacy / 未分类。原分类均来自真实发射证据而非不存在 Refine 的推断。真实同一对象/链接/执行（dev/ino 16777230/1254438783、16777230/1254438784；对象11312 / 最终执行文件34824字节）及20字节 stdout `loop\nouter\nouter\n34\n`、stderr 空、exit0 验证。日志 SHA-256 `4691b47dea24853ededd2021742a0172a5541b8d6a39662a4ebffc7079ac4ab5`。

这不是冻结13中的第十四项，也不能把其 Compatibility 计入冻结13的164个 Refine 分母。单独 **1 个真实额外 Project、2 个真实实例（1 Refine / 1 Compatibility）** 证明测试观察器能看到生产普通入口的实际 fallback。合法运行成功与迁移成功分账；该历史树的循环内 held owner 当时尚未核销（后继本地实际结果见 [当前缺口](#2026-12-26--当前四个已定位缺口与后继验收)），原窄独立持有者（仅正常耗尽后单次使用）实测仍归原树。静态已有 `independent_held_string` 单一引用 guard，尚须实际 gate 与两次同根 Shared loan / 退出清理定向证据；不扩大合同、不删除旧负控、不据此关闭 D10/SPEC-0341。当前此项仍本地未推送。

#### BR-04 两层具名 Map 字段与 Packet 投影 child（本地 73c69dad）

原始 468 字节源码（SHA-256 `4d4a903c70fc57505fe41178539ae2398a46c5a20031f1ad6da76c5d472fe9b0`）此前在 Pair 前置构造及 provider 准入处失败。此独立候选 `73c69dadc0c6f77ad47a3f0ebde400ad386b3157`（tree `92f430773d9eac040643f5cd4e055902fc305628`）实测四项定向均 EXIT 0（4/4），未合入 main。

- `original_nested_map_projected_child_uses_refine_and_retires_source_chain`：原始 single-like／Project-like canonical graph 中实际 `main`（Source0 span188..467）及 `consumeTable`（span123..187）均 Refine、最终 SSA/LLVM 验证；真实 `Table → bucket → values → requireValue(key) → Packet.text` Shared 链，key 借用在实际调用返回后结束，child 读取之后按 child、parent、Map、Bucket、Table 顺序结束，真实 `Own` consumer 移交同一 Table。不是公开 Project 的同对象路由证据。
- `nested_projected_child_keeps_full_field_path_and_direct_consumer_boundary`：反向／截断字段、错根及邻接直接消费者形态等拒绝对照通过。
- `nested_map_field_projected_child_ends_before_consuming_owner`：公开单文件及 Project 原生 `run` 都返回 0，精确 `left\nconsumed\n`、空 stderr。`nested_map_field_projected_child_rejects_owner_consumption_while_live`：交换消费与 child 最后读取后，双入口 `check`／`build` 实际 L0135（主诊断准确指向 `table` 实参），均无可执行物及临时构建物。

四份实际日志依上序 SHA-256：`b4e593b996d22d854691367a7913a6a79eaf33583fb152618c5c516e75e28d81`、`8284168bdb633b4260bc9ce2e43595bc7d4333d3387d704d2da91fe91ac62ecc`、`020e409338d86d2edaf863fc401c995ada5c84f551025906c33e16c4a0367ef3`、`204703a18d2200465e97fed762a8c1aa46d16961289b514c5561cc8612c080a9`。仅核销该同根、两层稳定字段及词法 child 的组合，不开放任意深投影、跨源／逃逸、直接两字段 consumer 或一般 provider 任意形态；不替代全量、双宿主、真实 Project 同对象路由或 Socket FD 验收。

### 2026-12-26 · 当前四个已定位缺口与后继验收

当前开工顺序、本地核销、待交付及 P1 独立诊断，统一见 [E2 当前剩余清单](../ownership-contracts/coverage-checklist.md#2026-12-26--当前剩余清单按真实缺口)。旧 `e2e2054` 的 CB raw（SHA-256 `36ba6cfe499eb772b8534ea0a965802ad4f254535bd11ef21e5b89e951e72cd3`）、imported selector raw（`181bdc746a5d133c7dc2fc8af20378e4221e30c63220b0884d9613429004ba69`，真实失败）、held-in-loop gate（`c61d1e12e4370dc274566acb90b08fc4592a967fc910009300eef440aa52feef`）及 direct factory gate（`5c3cc3288251f7d0354318361c101c91e059ed467e90d62a71983e29cb577438`）仅定位原实际缺口；诊断通过不等于迁移。历史 `e1d3e324` 未启动九项定向并随后实际编译失败；`e9a5acb5` 修正后前端实测 9/9。后续 `08913699` imported selector 严格 CG、factory 原样/提前 Return 物理与 nested 拒绝通过，公开 CF/LP 4/4、#994 受影响 Project graph 4/4；`352d04f1` held 物理与独立 routing 2/2，imported + factory 两项实际 Project test 2/2（独立三份 Project，共 11 Refine：4 + 3 + 4，含两个实际 generated PlannedThunk），零 fallback/未分类。两份 Project 日志 SHA-256 `bd4ac0f4345dc444ef4d0415a96cabc508cf548691cf604b609f4036b741fb4c`、`f4cba4e21db73b56a6b8a4921d5521ff0ebed824d823ed539820184674340e53`。

截至 2026-12-27 02:22 SGT，`10a366a6` 原 held 真实 Project 2 Refine / 0 fallback，反序打印另一个合法 Project 1 Refine / 1 Compatibility；两者 0 未分类、各原生同对象输出 20 B，实际日志 SHA-256 `dd2f00e1fb2ff97f2f6610b27d2d02cb34ec78425c0ee5364d3febb2541080d0`、`c54d35ebccb6759910073f7b1a5a5c9947095d25acf514bd14501158df157e29`。这是原顺序本地迁移及**合法反序仍回退**的实证；各额外 Project 与冻结13 / 164、有限普通/标准库普查分别统计，不重复累加或据此退役 D10。独立 CB `30aa89af` test-only planner-owned 与来源身份 2/2（6 正 / 2 负），真实 raw 动作已闭合但普通公开 receipt 仍缺，未进入本地交付线。该分支实际两日志 SHA-256 `70ae3e66cfd1582da5f0be2916923e55eb824767fd03b0e71a508f77ee0b18a1`、`0729cc006995fb46c4bca2f2275cbfa74009b06c5d604b993a7bde13a4c38e8b`。仅补受影响的交界，不机械重复上述已验项；本地证据非 main/PR CI。

### 2026-12-29 · V1-1498 原样索引调用与 Peer.number residual（本地、未交付）

固定实测候选 `1a2da06cda53afc7d4930322d5a7aa9709672687` / tree `1f38a7b03c3c80a1b08bec29b562616b4127a39d`，
直接基于 official main `a7bb50f6a797bbff9e1d35fd6d52c0c97bd6650f`（#1003）；只复用先前实际核销的
`50af07bebf1fca46d6cda2c22083b007d92f8bb3` bounded MutableList 索引 Shared member，以及
`6646125c60580908b0273706b589e4e9b2e76495` 同源普通 instance expression body、独立非资源类、一个 Int Copy 字段的 getter。
相同源码先前 `50af` 中六个 `Peer.number` 实际 family admission 为 false，虽 main 已 Refine，method 仍 Compatibility；
本节是新基线真实串行验收，不倒算旧树分母或将定向开发称为已合入。

- [严格原样观察器](../../crates/lang-codegen/src/ssa/unit_lower/compatibility_census/v1_indexed_method_1498.rs)：
  三原样 read-only/read-method/read-helper × Single/Project 布局，实际普通 Unit 通过 SSA/LLVM；main 六个、Peer.number 六个均 Refine，
  method span 30..57（裸源）/ 42..69（package 源）；每例确切同一 incoming Shared receiver 被一次 HeapFieldRead 读取、同一个 Int 结果 Return，
  无 incoming End/Drop，ordinary-verifier-valid 的同类型常量替换被源与物理 oracle 拒绝。原索引 caller 的元素 Shared loan 在 root Drop 前结束；
  read-helper 中 `numberOf` 两个实际 Compatibility（span 60..99 / 72..111），仍是合法 residual。
  该有限已验证原样分母 **12 Refine / 2 Compatibility / 0 未分类**。
- 五种 indexed 邻接形态（动态 index、var、factory、inout、field）双布局不获取新窄 lane；
  另两种 getter 的合法宽邻控（两个 Int 字段／额外成员）双布局实际 verified SSA/LLVM 且 getter 保持 **4 Compatibility**，单列分母。
  不扩大任意形参、通用 receiver、泛型、可变/逃逸借用、ABI 或 Guide。
- [公开 native 原样验收](../../crates/lang-cli/tests/native_cli/v1_indexed_shared_member_1498.rs)：
  三原样 × 两入口实际 check/build/run，6/6 exit0、stdout 恰为 `7
`、stderr 空；
  index1 原样派生边界对照 × 双入口 check/build 完成，实际生成可执行物两次 SIGABRT，
  stdout 空、stderr 以 `abort: index 1 out of bounds for size 1
` 开头。
  以上由实际默认 non-test 编译器及测试程序中的严格断言证实；临时 native 输出/可执行物随 fixture 正常清理，
  不声称其单个内容散列或 Project 同一 object 路由。

三个 CG 和两个默认 native CLI 精确选择器各执行一项且 PASS（5/5），workspace all-target check、受影响 default/feature strict Clippy 均 PASS。
原始 evidence `cache/evidence/d10-1a2da06cda53-actual-20261229-063013/`，
identity SHA-256 `0387136618c8eebb478d4e72be5e36b349ce9bb31effff6e94f3e410cceff9db`，
results SHA-256 `ad5680ae9710b055874f4d02fad01bcc054e0e66fa24a27276b0a177a2b18229`；
12 个记录的 24 个 stdout/stderr SHA-256、三件留存实际 Cargo artifact 身份及文件散列均已独立复核。

| 选择器（精确模块中唯一登记） | stdout 日志 SHA-256 |
|---|---|
| `v1_1498_indexed_shared_member_strict_originals` | `0c8528d33ccf5b47180fb9fa7f2ccb91a576031604ded3584a9ac21f54007f23` |
| `v1_1498_indexed_shared_member_adjacent_refusals` | `5a12037a9ca0177ce15ed13dcc91ebedf3da1caf1238f93bd6cfba4f16bc3cd8` |
| `d10_peer_member_keeps_wider_scalar_getter_controls` | `b7d258fbb7aab5878c3bb212486f9ce081dcc4f4d9de6597bdbddba4ad4a6d0b` |
| `v1_1498_original_indexed_shared_member_and_helper_native` | `0f8f4dcf6041fee7c8f35f2a002f785d61f4928fcfe732392477280ac5fb0771` |
| `v1_1498_indexed_shared_member_bounds_abort_before_call` | `d789fa56707bd91448f1f6a3cb81c79363f3c0e0668042ecc157cd9b249bedc9` |

五个 test runner stderr 均为空，SHA-256 `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855`；
实际 CG feature test binary `bee9387855cfcede0e754d97699e00b9d08dd09ca33d10333f95244ac957a719`，
normal default kovenc（non-test）`91e06b4de3b99e95feaa0e05930f44fdc63a4b7065e81f91e192350d9aceed08`，
default native_cli test binary `58099fe177fe795824a468db14c68afec2ea9cd8d2b25692e9e53ca63d9cedc8`。
仅核销这组有限窄形状；保留 `numberOf`／宽邻控等真实 Compatibility、旧有效测试及原生故障 oracle。
未运行最终完整语料、正式双宿主 CI；不关闭 SPEC-0341/D10 或声明所有合法/生成函数 Refine。

### 2026-12-29 · V1 P1 Map key / Lines provider / constructor display 定向实际验收（本地、未交付）

固定实测候选 `26efc1225d0766aa347234df1155bdd1b9c91841` / tree `13d7463a37ee8efe3eea0b84e03177fbb60afcc9`，
parent `1f4f5eba902f656f3e9fe4eb4ea2a0b295b9877b` / tree `818e2e7536f58445531a8b0ea36c1aadc69f1e23`；
合批基线 official main `a7bb50f6a797bbff9e1d35fd6d52c0c97bd6650f`（#1003）。
当前树 **5/5** 精确选择器通过（CG 3、默认 native CLI 2），workspace all-target check、受影响 default/feature strict Clippy 均 PASS。
parent 的三个未受影响 PASS 另列，未在本树重复执行，不计入当前 5/5。

- [V1-1498 原样独立 Map key](../../crates/lang-codegen/src/ssa/unit_lower/compatibility_census/v1_map_boundary.rs)：
  direct、已有借用绑定、later-use 三个原样 × 两布局，普通 Unit 实际 **6 authored Refine / 0 Compatibility / 0 未分类**，
  每例实际 final verifier 恰 1 且 SSA/LLVM 通过。独立不可变局部 owner 的直接 String 字段 key（与 Map 根不同）、同调用两条真实 Shared loan、
  child/parent End 与 Map result loan/根的清理顺序；later-use 的同一 key owner 仍活至实际 HeapPayloadPlace→FieldPlace→Shared BorrowBegin→
  PrintString→BorrowEnd→Drop，严格来源与 producer 链通过。direct/later 两组四次新 gate 为 true，原借用绑定两次为 false 且仍走旧合法 Refine。
  var owner、nullable owner、var field 三个邻控 × 两布局，新 gate false、实际 UnsupportedNode 六次、final verifier 0，不算已发射 route。
  parent `1f4f5` 的 later-use 物理断言错误已按真实 verified SSA 表示修正；不扩大 receiver、nullable、任意字段、多个根或 cursor 能力。
- [V1-1499 原样 Lines provider](../../crates/lang-codegen/src/ssa/unit_lower/compatibility_census/v1_lines_1499.rs)：
  direct / named 原样 × 两布局，四次实际 ordinary SSA/LLVM 通过、final verifier 各 1；四个 authored actor（pick/main/initial/value）每布局均 Refine，
  **16 authored Refine / 0 Compatibility / 0 未分类**，独立于 Map。真实 completed-route 集合每布局 16，四布局 **64 Refine route 记录**
  包含上述 16 个 authored 及 48 个 std-only 记录；后者不是另新增用户函数或同对象 Project census，不将两个分母相加。
  direct 两布局原有无花括号 Return 源形态得到实际 anchor=true、transfer-exits=true；真实 true Return、false-tail Return、exhaustion 各路径
  唯一 provider End/Drop（两布局共六条适用物理路径），真实 raw Shared/env Exclusive、实际 CallReturn End 及两个 Named Drop，
  原有返回值运输及标准源实际调用身份保持。四种邻控（suffix、nested、other-provider、other-owner）× 两布局新 anchor 全 false；
  六个真实 UnsupportedNode、另两个可由既有路径合法 lowering，不强制其它合法家族回退。
  [公开 native](../../crates/lang-cli/tests/native_cli/v1_lines_provider_1499.rs) 原样 direct/named × 双入口四次 `ok
`，
  只替换 input literal 的独立 false/exhaustion 对照八次（四次 `:x
`、四次 `
`），合计 12 次 check/build/run exit0、stderr 空。
  不扩大任意 provider、loop/suffix、提前退出或外部借用的合同。

本次实际 evidence `cache/evidence/e23-26efc1225d07-actual-20261229-063646/`，identity SHA-256
`6f9082a700245c7fc5577e5ea19f57dd7d3609548fb7191774f8911f84fccc8b`，
results SHA-256 `b9eace4bfd11a7a23583dcf993624b82641110014e804726e320baa92f0e3237`。
12 个记录的 24 个 stdout/stderr SHA-256、16 个 Map/Lines raw 与 package 源 SHA-256、实际三件留存 Cargo artifact 及文件散列独立复核。

| 当前精确选择器（实际各执行 1） | stdout 日志 SHA-256 |
|---|---|
| `v1_1498_direct_map_key_strict_verified_regression` | `804aa1c6d96221f45ff8d13e8527043c56eb00c28fe5002d77137c167e4d07af` |
| `v1_1499_lines_provider_strict_originals` | `c646cf045ffd199d7110688460fccd98828eca21147439e057241005f0ad5147` |
| `v1_1499_lines_provider_adjacent_shapes_do_not_acquire_anchor` | `2dd0bee8f29f7a45f6329ce98fdbe736e4054ae7e5c3b008211171f296f7e922` |
| `v1_1499_original_lines_provider_native_both_entries` | `942bb96c5e7218508cf2a79220610a2269a11dc56c3c04e133556624a5dbe499` |
| `v1_1499_lines_provider_false_and_exhaustion_native_companions` | `cf5942e66ada32d2fd0ba4f6a32a489d69bf55f5fe1a89c4361d85f36bec54f3` |

五个 test runner stderr 均为空，SHA-256 `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855`。
当前 CG feature test binary SHA-256 `00aa9fe8049febfb6e7013e817c6375379c8d9dbda61aede512a6aa1067141b9`，
默认 non-test kovenc `0716e8c7df3c15358e3e0823d79fd5c5895138072451a34405c7f44e15e6c517`，
默认 native_cli test binary `15a24cbe5557de65b7334491eb26936de872c6e253b894833783a2dc013cbf89`。
实际 native 每项输出、exit 和可执行物身份由上述 authenticated test binary 断言，临时 native artifacts 随 fixture 清理，
不声称单项可执行物或 stream 内容散列、真实 Project 同一 object route。

未重复运行的 **parent `1f4f5` 独立三项 PASS**（parent 曾有 Map later-use oracle／Lines anchor 等其它失败，不记全绿）：
evidence `cache/evidence/e23-1f4f5eba902f-actual-20261229-062328/` identity SHA-256
`de9bbc46605817c758c2d8fc8d262b91667ecff750fc4f534f17f9664a2fc349`，results SHA-256
`3056dabb17085be41a4fccaade6a6357aa2a35371bc771a93f9d8f67292a3225`；三项各自日志与本次 provenance 引用逐一核对：

| Parent 未变选择器 | 实际有界结论 | stdout 日志 SHA-256 |
|---|---|---|
| `v1_1498_constructor_chain_actual_failure_boundary` | 原非资源构造临时 Long Copy 字段与 value-class 正对照 × 两布局，真实 final verifier1、SSA/LLVM；六个 authored Refine；唯一真实 CallReturn Temporary Drop 及负控 | `a700b75fb07b72257b7af3fcd41b452480a7568c5c16e35ab4f3347f8c590f2b` |
| `v1_1498_independent_map_key_checks_builds_and_runs_both_entries` | 三个 Map 原样 × 两入口实际 6 次 `3
` 或 `3
h
`，exit0、stderr 空（本次仅重验受影响 CG） | `2fb203793250ce34c110ebc637277364c5c05a4ed3ce006a77354771b4962c6d` |
| `temporary_long_field_display_originals_build_and_run_in_both_entries` | 两个原样 × 两入口实际 4 次 `3
`、exit0、stderr 空；本次未改变其源码、oracle | `37830c165192e7255e735d485e84661477ecb7a548283b8cdc784d36411660af` |

只核销这些固定窄组合，不把未验的 1500 receiver、其他 P1、E2 现有私有阶段、D10 全部合法/生成路径或 SPEC-0341
标为完成；无正式完整语料、双平台 CI 或 main/PR 交付结论，不变更 Guide、Spec 编号或语言/ABI 合同。

### 2026-12-29 · 合流当前 E2/E3 / V1 P1 / D10 定向实测（本地、未交付）

固定候选 `73bef8a120ae0c8992fb8fa6c464ff28738f453f` / tree `8abfd863468b9ce5fb9ac95cf645d459e285103b`，
直接基于 official main `a7bb50f6a797bbff9e1d35fd6d52c0c97bd6650f`（#1003）。
精确本地合流先前 E2/E3 候选 `7299c405e7759e9fdb7134b83a4399997a2afb05` 及上面独立实测的
V1 P1 `26efc1225`、D10 indexed/Peer `1a2da06c` 和两份组件证据；保留上述历史分母。
全新当前候选 target 实际 **14/14 精确选择器通过**（CG 8、正常默认 native CLI 6），workspace all-target check、
受影响 default / feature strict Clippy 终态均 PASS；本次十四项全为该固定树重新执行，不采用先前组件的 receipt 冒充当前实测。

| 本树实际 CG 有限分母 | 已验证实际结果与边界 |
|---|---|
| BR-X03a exact 原样 BorrowCall initializer · 320 B，SHA-256 `878b030c1feb81b6b024f3c6de838c3a3d0c5bb15ff71760ef32a2e282f7774d` | rooted/memory 两布局的实际 main（204..319）/next（91..147）均 Refine，共 4R/0C/0U；真正同源 `node.next` 为来自 incoming Shared 的 field1，BorrowReturn 同 child，无 incoming End 或 Drop；实际 caller 原根 call→rebase、child/root End 与 lexical owner Drop，精确 null 极性/输出及错根反证。错根属独立结构/生命周期拒绝；ordinary-verifier-valid 的完整边交换／额外输出均被严格 oracle 拒绝且恢复原 verified Function，通过原实际 SSA/LLVM。非任意游标，未在本轮另跑该原样 native。 |
| V1-1498 Map direct/bound/later-use × 双布局 | 6 authored R/0C/0U，final verifier 每例1。同一独立 key owner、精确 Shared/Map result loan 与真实 cleanup；later-use 的 HeapPayloadPlace→FieldPlace→BorrowBegin→PrintString→BorrowEnd→Drop 严格身份成立；direct/later 四次新 gate true，bound 两次旧合法路径。var owner/nullable owner/var field × 双布局六次 gate false、实际 UnsupportedNode/final0，非新发射路径。 |
| V1-1499 Lines direct/named × 双布局 | 16 authored R/0C/0U，独立 completed-route 分母 64 R（含这16和48 std-only 记录，不相加）；实际 final verifier 每例1，direct 两布局真实 anchor/transfer-exits true，三个退出 provider End/Drop 恰一次（六条适用物理路径），真实尾调用 owner/loan 清理、返回值来源保持。八个邻控新 anchor false（六 UnsupportedNode、两旧合法路径）。 |
| V1-1498 constructor display 原/值类对照 × 双布局 | 6 authored R/0C/0U，四次真实 final1、SSA/LLVM，原普通临时 Long Copy 字段及唯一实际 CallReturn Temporary Drop 的身份、顺序及缺失/重复/错误凭据反证通过。 |
| V1-1498 indexed/Peer 三个原样 × 双布局 | 实际 main6R、Peer.number6R、helper numberOf2C，即 12R/2C/0U，method span30..57/42..69，精确 imported Shared、sole HeapFieldRead→同 Int Return，无 incoming End/Drop，普通 verifier 允许的常量替换独立拒绝。索引实际 zero index/element Shared 与 End 后 root Drop。5 种索引邻控 × 2 不取得新 lane；两个 wider getter × 2 实际 verified SSA/LLVM 且仍4C，分开于原样分母。 |

当前正常默认 non-test CLI 实际重新 check/build/run：Map 三原样 × 两入口六次（`3
` 或 `3
h
`）、Lines 原样／false／exhaustion
两源 × 两入口共十二次（四次各 `ok
`、`:x
`、`
`）、constructor 两原样 × 两入口四次（`3
`）、
indexed 三原样 × 两入口六次（`7
`），合计 **28 次正常 native**，exit0、stderr 空。
另 index1 边界对照 × 两入口 check/build 后 **2 次真实 SIGABRT**，stdout 空、stderr 以
`abort: index 1 out of bounds for size 1
` 开头；是预期失败边界，非正常 run。
实际构建产物及每项输出由通过的精确 test binary 断言，临时 native executables/streams 随 fixture 清理，不声称其独立内容散列或同一公开 Project object 路由。

当前完整原始证据 `cache/evidence/e23-73bef8a120ae-actual-20261229-064913/`，
identity SHA-256 `2d056adc9e97e8229ef7a12032a8de6f963205e9f111c259db5203223315097d`，
results SHA-256 `82c4976a643f93c8ac868077294d8e7bb7ae872fefc1ef18a07b1733e139c1a5`；
21 个实际记录的 42 个 stdout/stderr SHA-256、26 个 Map/Lines/constructor/indexed raw/package 源 SHA-256、BR-X03a 原样与三件留存实际 Cargo artifact 散列均独立复核。

| 当前完整精确选择器（各实际1次） | stdout 日志 SHA-256 |
|---|---|
| `ssa::unit_lower::compatibility_census::v1_map_boundary::v1_1498_direct_map_key_strict_verified_regression` | `ae5134c17e72074a2970c533628be6a1dcf7d18ed10f90283728d4b1b336ea18` |
| `ssa::unit_lower::compatibility_census::v1_lines_1499::v1_1499_lines_provider_strict_originals` | `651ff00370ede23ccd31907c64af1f572a938e337690175a8097402fd3210620` |
| `ssa::unit_lower::compatibility_census::v1_lines_1499::adjacent::v1_1499_lines_provider_adjacent_shapes_do_not_acquire_anchor` | `c471bccd73eccca3533209c5607b976c21216f290546738e666542001b6e2336` |
| `ssa::unit_lower::compatibility_census::canonical_std_graph::v1_constructor_chain::v1_1498_constructor_chain_actual_failure_boundary` | `caff267923ccd74781ff69eda0dea24a7223b66c65617fdb2e207380d6dbcca6` |
| `ssa::unit_lower::compatibility_census::v1_indexed_method_1498::v1_1498_indexed_shared_member_strict_originals` | `5faa65233f147609489814f4135487d28fbc9593ba10436623639927bb19af0f` |
| `ssa::unit_lower::compatibility_census::v1_indexed_method_1498::adjacent::v1_1498_indexed_shared_member_adjacent_refusals` | `e7f51a81fc12367ee36f20cf1db95a51e041b1789dfb680bdf500741d0b5ca26` |
| `ssa::unit_lower::compatibility_census::v1_indexed_method_1498::peer_member::d10_peer_member_keeps_wider_scalar_getter_controls` | `a811b92ec75e1839c48dde2cc48e5d14a82dc253d4ca7e2df86cf2ae4c8ed121` |
| `ssa::unit_lower::compatibility_census::canonical_std_graph::brx03a_initializer::brx03a_cursor_call_initializer_actual_root_callee_and_lexical_cleanup` | `669af92f3aac4ab3bbbb21150605b3baae6315e9458e97b7ae456795cc9e0400` |
| `v1_map_direct_key_1498::v1_1498_independent_map_key_checks_builds_and_runs_both_entries` | `21e27d8443c2ba88e0cd0d04f0ccfbbc689f11b1ce0fe0b1ec72f7d94dfb0eef` |
| `v1_lines_provider_1499::v1_1499_original_lines_provider_native_both_entries` | `26cceb2188e837869900d74d582b23b1320b04458f970fa6e3edb0753283843a` |
| `v1_lines_provider_1499::v1_1499_lines_provider_false_and_exhaustion_native_companions` | `4c51b40adcc424d63b49ce37b125654c0db7b7a0e0824df125695cc091f90584` |
| `temporary_field_reads::temporary_long_field_display_originals_build_and_run_in_both_entries` | `88617ddc3ad892d79df687218d683e9d17140ddae0b10289fe1c4041b9cc963e` |
| `v1_indexed_shared_member_1498::v1_1498_original_indexed_shared_member_and_helper_native` | `c09d266d4f17039cd709a3c9c9464cd6dd60b7482ae66819603f502e956862df` |
| `v1_indexed_shared_member_1498::v1_1498_indexed_shared_member_bounds_abort_before_call` | `54c8816f1c7a2ac7c09250d5a74b35fd38eadd3aa74507824642a402c3a4fd34` |

十四个 test runner stderr 均为空（SHA-256 `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855`）。
当前实际 CG feature test binary `f90c5b5ee2f748525d930a8c9b1d40a9843d93715c74b46cee3eb1b9a41e8de7`，
normal default kovenc（non-test）`8c72fba14f9753ef7805cdca208ce04b243517de802e726470344e19b468aa1f`，
default native_cli test binary `dada475b9166c72b431ae995df47170fac2c5d869239107c4e754f270ba63236`，
均由对应 Cargo JSON 的唯一 executable/source/profile/features 记录认证，实际文件散列独立复核。

本节只签收合流固定树的上述实际窄验收，不把其他私有阶段、未验合法/生成路径、1500 receiver 或 `numberOf`／wider getter residual
标为完成。保留真实 Compatibility 消费者与旧有效测试，未运行最终完整 corpus、正式双宿主 CI，不关闭 SPEC-0341/D10、不改变 Guide/Spec 编号/语言或 ABI，
不能视为已提交 PR 或已合入 main。


### 2026-12-29：D10 helper forwarding、CF-X04、BR-X04 私有观察后续合流

本地固定候选 `b6d8a82a43b4413e0bbb3874348e99745d026db3`（tree
`bceb37da5078fbe0348ef14ce174187f73616445`，direct parent `93e6c5cf03ea826cf8f64b213aa2b0a1bc8666c5`，official base `a7bb50f6a797bbff9e1d35fd6d52c0c97bd6650f`）。
本轮复用上轮成功的 target 作定向构建，所有本轮 14 个精确 selector 均实际执行并通过（FE 7、CG 5、CLI Project 1、default native_cli 1）；
另外四个编译、四个列表及 workspace all-targets check、affected default/feature strict Clippy 全部 rc=0。前轮 73bef 的其他验收仍是历史记录，不重复计入本轮。

- D10 `numberOf(p: Peer): Int = p.number()`：原 read-only、read-method、read-helper 各 memory/rooted 两布局，main 6R、Peer.number 6R、helper 2R，合计 **14R/0C/0U**，实际 SSA/LLVM 验证。
  helper 真正进入 Refine，源限定 DirectCall 使用入口 Shared loan、无实参，返回同一 Int；不结束或析构 incoming receiver。沿用精确物理与变异 oracle。
  两个 wider getter 控制各两布局以及两个 wider helper 控制各两布局分别仍为 Compatibility（4C+4C，独立于 14R），原 indexed 邻界拒绝另行通过。
  默认 non-test `kovenc` 两入口重新实际 check/build/run 三原例（6 次，stdout `7\n`、exit 0、stderr 空）；本轮未重跑另一个 SIGABRT 专项，保留前轮真实记录。
- CF-X04 原三源：正/反 registration 的独立真实 FE/CG 物理观察各 5R（10R/0C，非 Project 分母）。真实分支路径 true: Sink(0)→Drop(2)→Drop(1)→Return，false: Sink(1)→Join→Drop(1)→Drop(0)→Return；源、移动/Drop 凭据和普通 verifier-valid 变异与独立 oracle 均通过。
  原三源真实 Project 同对象 Basic admission：Guard.deinit、work、main、两个 sibling sink **5R/0C/0U**；实际对象 9872B、链接原生 35192B，运行 stdout 72B 精确 fixture、exit 0、stderr 空；两个 moved-root 负控保持 L0131 且无 artifact。不同观察分母不得相加作为全局 census。
- BR-X04 FE 七 selector 全通过：真实 source[0]/source[1] 及单/拆源布局的静态 shape、实际 acquisition/loan/retirement、精确 source/owner/address/二级 field、End/Drop 点与先后顺序、封闭私有 handoff；活 root move、重复 index row、邻界、错来源/分析和 scope 逃逸拒绝保留。
  feature 私有 projection 回调前/中/后的普通 validated handoff 仍拒绝（原 L0162 路径未公开）；本轮没有 BR-X04 CG/public/native 接入或 ABI 扩张。

证据目录 `e23-b6d8a82a43b4-actual-20261229-072341`：
`identity.json` SHA-256 `11dbbd375541688d1adede59ac7b975b2335cacabc5d97e17d8a9ef77fb4f2d1`；
`results.json` SHA-256 `2c2bd06e71723545dc44d6d718394b431b02fd8d14f44a5b956bc4102ee9ab4c`；25 行/50 stdout+stderr 文件均独立复核。
实际 retained artifact SHA-256（各 Cargo JSON 唯一 executable/source/profile/features 认证，并重算文件散列）：

| Artifact | SHA-256 |
| --- | --- |
| FE loan-observation test | `2c5106e902f5802298443a3dd2677061c8afb0d8b1c1febe7752193e517f2d51` |
| CG loan-observation test | `2894717a5d125fd908c81b302b5f032715ce883b28625ea935c92446181d43ca` |
| CLI project-route-observation test | `61ea0db4667ec7b63d621640f7607c527f15f4c6b651e27fe2587c771c5bc680` |
| default kovenc non-test | `c6dba67272a62c4b7b6c7c5ebf1d47154cdc76622e98c9843cb7c6a46e4712e7` |
| default native_cli test | `3e04f00322ae01c05979e3a5af86555f91ae304fccbebb7782c87b73208e5384` |

| 实际精确 selector | stdout SHA-256 |
| --- | --- |
| `ownership_checking::compilation_unit::dataflow::borrow_binding::indexed_lexical_probe::handoff::brx04_feature_projection_is_exact_scoped_and_never_published` | `900d4f777479a74036f0a39b6443898e523054794c52399006455e25c7ad23f3` |
| `ownership_checking::compilation_unit::dataflow::borrow_binding::indexed_lexical_probe::handoff::brx04_sealed_private_handoff_requires_completed_actual_address_and_source` | `64c103073fb976cf368f106db2994f7bc2bf8df7a54010176807638fb5bfe166` |
| `ownership_checking::compilation_unit::dataflow::borrow_binding::indexed_lexical_probe::brx04_observes_actual_lexical_acquisition_without_publication` | `fbad8f80d29e6d42ccfcfb8ec36e966c6c34388d73ea6199b69b5b478ef38d2e` |
| `ownership_checking::compilation_unit::dataflow::borrow_binding::indexed_lexical_probe::brx04_source_observation_refuses_adjacent_unapproved_shapes` | `62ff361eadfc131f89b5c3f43f348fa2a96a361bb7e13c46e7b41b4d43d76234` |
| `ownership_checking::compilation_unit::dataflow::borrow_binding::indexed_lexical_probe::brx04_private_actual_loan_and_retirement_keep_exact_source_root` | `469f519d56248693d006b269decf1132a794c8797edfff72cbfea171bc2ef7ad` |
| `ownership_checking::compilation_unit::dataflow::borrow_binding::indexed_lexical_probe::brx04_private_actual_shared_loan_rejects_live_root_move` | `22c4da8c64c3a09686c07d44149c464d2582079bc9f796e1cd0f5f452abb5664` |
| `ownership_checking::compilation_unit::dataflow::borrow_binding::indexed_lexical_probe::brx04_private_duplicate_index_rows_refuse_without_authority` | `da5b70340518d68d7a3994bdecd7980b4ebfcd8dcd9d212748bf7785ed65e092` |
| `ssa::unit_lower::compatibility_census::v1_indexed_method_1498::v1_1498_indexed_shared_member_strict_originals` | `1ed3ddea2082e9b967e9d5bfcacb0783bab2a1686ed7634e0a3dbe477985bef1` |
| `ssa::unit_lower::compatibility_census::v1_indexed_method_1498::helper_forward::d10_numberof_keeps_wider_getter_controls` | `99c42c627ef5b04fbab2fca20e4d47c6ebb1a7d01521343684bdbf97b22e7d24` |
| `ssa::unit_lower::compatibility_census::v1_indexed_method_1498::peer_member::d10_peer_member_keeps_wider_scalar_getter_controls` | `461dcb74942593148e9058479440030e81cb43e155caaa70107956b961ee19fb` |
| `ssa::unit_lower::compatibility_census::v1_indexed_method_1498::adjacent::v1_1498_indexed_shared_member_adjacent_refusals` | `d5cfe8c592e0e44dc7643342d060a1a2be3d98a5381798f2ca94027a08c2f74f` |
| `ssa::unit_lower::compatibility_census::cf_x04_early_return::cf_x04_early_return_actual_move_and_physical_cleanup` | `d9100954615639b5b663e2eae8ad4c8062d71392908c67f9bdccba5c0b18402a` |
| `frozen_project_routes::cf_x04::cf_x04_early_return_observes_actual_sibling_project` | `4bc051e769969c1699ddebccce28e55542c95f642853f124044e46b20199ee90` |
| `v1_indexed_shared_member_1498::v1_1498_original_indexed_shared_member_and_helper_native` | `0fff8398cb68e560e18d441b0b43cad7afb3881cba7dcd1607cccfddc6ca85ac` |

十四个测试 runner 的 stderr 均为空（SHA-256 `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855`）。
本轮仅签收以上固定树实际窄验收；尚未完成全量合法/生成路径 census、正式双宿主 CI 或 Compatibility 全局退役，不关闭 SPEC-0341，不改变 Guide/Spec/ABI，不等同于已推送或已合入 main。


### 2026-12-29：D10 SPEC-1424 nested_key 精确 expression field 输出

本地固定候选 `0d7eff5c80062b8ff1b770ab0aba092916e120a8`（tree `35be1e308968dbcc1a82d6927446730efab68549`，
direct parent `b6d8a82a43b4413e0bbb3874348e99745d026db3`，official base `a7bb50f6a797bbff9e1d35fd6d52c0c97bd6650f`）。
上轮 b6d8 的 14/14 记录按 `7e9c2b61a2666bcb62c25625dbffc154d4f1604b` exact documentation 顺序保留；本轮仅重新计入三个 affected selector。

- 原 frozen source 240B SHA-256 `5dd346ce58b21638b51f84398821bd608d173376724e5e34b7d02f41cbaef021`，带 package SHA-256 `27dd4a614f697fb7fb1c387897412258b4d3fdcd9ca33a3df4f18912ba7af62e`。
  实际 `read(p: Part): Unit = println(p.value)` 新窄 gate=true、family=true、Refine；实际 incoming Shared formal 与 typed concrete String field 身份、同源唯一 Shared child loan/CallReturn End，无 incoming formal End 或 Drop。真实 SSA `SharedHeapFieldLoan→PrintString→BorrowEnd→Return`，source span/producer/loan/cleanup 被验证；read/show/main 两布局各3R，合计6R/0C/0U，独立 SSA/LLVM 验收。
- 两个相邻合法形状各两布局仍不被本次 expression gate 接入：旧 Block `println(p.value)` 路径继续 Refine（2R），parenthesized `println((p.value))` 保留 Compatibility（2C），正常 SSA/LLVM 均通过。这四次观察是边界负控，不合并正例分母。
- 同一真实 Project 原件、Basic admission、`app.main`：read/show/main 3R/0C/0U；来源和 incoming DirectCall 均认证，实际对象7472B、链接可执行35272B，运行精确 stdout `A\n`（2B，SHA-256 `06f961b802bc46ee168555f066d28f4f0e9afdf3f88174c1ee6f9de004fc30a0`）、exit 0、stderr 空。Project 分母不与 CG 两布局相加；未重新执行无关 default native_cli 专项。

证据目录 `d10-0d7eff5c8006-actual-20261229-073301`：`identity.json` SHA-256 `283f6d7e0a99ccca9952fb2882b3d82f28397b573441332068e8b764d4b20df5`，
`results.json` SHA-256 `570612c8fb2b878af8a8e6ce59d2bcfb774f7ddf5afed34da8b58a3de2ef3c8f`；10 行/20 个 stdout+stderr 文件全量复核。
CG loan-observation test artifact SHA-256 `60b9d99bc713c3a7f0b04260ce2eda60918f92f98f91a1f369d4e5f315468da0`，CLI Project-route observation test artifact `c81fef77c081065c59c09c2b465194e490fd15dba2daeaaea09770c4278d3cca`；
各 artifact 唯一 Cargo JSON source/features/test profile 与文件散列均复核。本轮两编译、两列表、workspace all-targets check、affected default/feature strict Clippy 均 rc=0，三个精确测试各1 passed/0 failed/0 ignored：

| 精确 selector | stdout SHA-256 |
| --- | --- |
| `ssa::unit_lower::compatibility_census::spec1424_nested_key::frozen_nested_key_reports_actual_read_route_and_field_loan` | `4366503df3fce0898de86c2d72111700fadd21220c459d006ca33a6879363c1e` |
| `ssa::unit_lower::compatibility_census::spec1424_nested_key::expression_field_output_adjacent_sources_do_not_use_the_new_lane` | `646049c43b8f0b423956f56a8f98ce392ca68e93e6259b5ec79a63ad0c69630c` |
| `frozen_project_routes::v1_spec1424::frozen_nested_key_actual_project_routes` | `3b27b933b9e82b07697152f29e4efe3a8eba9943776097eb0b6f43dfbf3a22d2` |

三个 test runner stderr 均为空。此处仅关闭 exact nested_key 原例的局部迁移差距，保留相邻合法 Compatibility 和尚未核销的其他消费者，不关闭 SPEC-0341/D10；非全量 corpus、非正式双宿主 CI、不改变 Guide/Spec/ABI，未推送或合入 main。


### 2026-12-29：V1-1502/1490 abort transport 与 D10-R14 单个强制测试退役

本地固定候选 `a323217b608a42f41f73123c23e690f73731892b`（tree `caadf27cca9f7739819aee2252a0a43f621b96ac`，
direct parent `75baeb6604e624d13153319b949d6fb38f711ac9`，official base `a7bb50f6a797bbff9e1d35fd6d52c0c97bd6650f`）。
原本轮 runner **exit 1**：请求的 `native_return_control_tests::grouped_call_argument_while_return_uses_the_same_prefix_owner` 未在实际列表匹配（`matches=[]`，没有执行测试），其余13个测试均实际通过；不是产品测试失败，也不能将该未匹配项记作 PASS。
后续在完全相同 SHA/tree、同一已编译 default CG binary 和已记录测试列表上订正为真实 selector `native_tests::return_control_tests::grouped_call_argument_while_return_uses_the_same_prefix_owner`，独立 runner **exit 0、1/1**，无源码或重编译变化。
两个独立 receipt 合计14个实际精确 selector 通过（13+1），无重复计数；原 runner 的四编译、四列表、workspace all-targets、default/feature strict Clippy 均 rc=0。不是单次全绿 runner 或正式 CI。

- V1-1502 Result join、V1-1490 String conditional/terminal：八个 abort transport shape 回归均通过，包括 current generation、单/多前驱 common owner、旧 alias retirement、literal backing 和 preserved intermediate edge；源限定且避免同一 owner 重复携带。
  原 seven exact raw sources 各两布局（14）实际 ordinary lower、final verifier 恰一次、SSA/LLVM 通过；1502 authored12R 与1490 authored12R，共24R；另有12个 stdlib exitProcess route，completed route records 共36R/0C（16+20），不是额外用户函数或 Project census。
  默认 non-test kovenc 真实 check/build 14/14、safe native execution 12/12：1502 direct/alternative 两布局 stdout `e\n`、exit 0；1490 second_empty/order_swap 两布局 stdout 空、exit 2；arg_last/bound_arg 两布局 stdout `xa\n`、exit 2；所有执行 stderr 空。1502 minimal 仅 check/build，未运行。
- D10-R14 原 grouped-prefix fixture 337B/包布局349B 原字节、输出与 physical source/incoming oracle 保留，仅退役原 native test 的一处 `with_per_family_lowering` 强制包装。
  `git grep -n with_per_family_lowering\(`（仅 crates，literal call spelling）45→44；其他强制/Compatibility 消费者未删除。订正 selector 的实际 default native test 经正常入场（family=true/migrated=true/accepted=true），原生 stdout `outer loan\ndone\n`、exit 0、stderr 空。
  独立 actual Project 同对象 Basic `consume/work/main` 3R/0C/0U，object7632B、exe34824B、stdout16B exact、exit0、stderr 空。该分母不计入 P0 24/36 route records。

证据一 `e23-a323217b608a-actual-20261229-075220`：identity SHA-256 `997cb09fdbb53f73d533c83e3a062ae0417298458f21d992a5fbd1bc46490a5d`，results `08f808e4580d3baee1ce0e2abb4edfb7828c0fb5d156ac72163a57b596142f3e`，25 行（24实际 PASS及1未匹配）；24行48 stream 散列全部复核。
证据二 `e23-a323217b608a-r14-exact-selector-actual-20261229-080042`：identity `aef11107911856dfbc1badd9d7d8f0380ad08b84a535e4936d1683dd1cc564fb`，results `8a778e146293b131158ca0127efe0824e24a26f0cf5e9d00bf7422160528b525`，1行2 streams 全部复核。
订正 runner 绑定原 default CG list SHA `17b3adac9c47fe4cea54a24dcea14e8e6448c630617bc61d0098c7952c942cc0` 和 artifact receipt SHA `157deaf03b90b0e5936ab90c4593084234f0ca767fc4bca54516dffcbd722604`，两者重算一致，明确原 selector 未运行。
实际 retained artifact SHA-256（均实际重算及唯一 Cargo executable/source/features/test 验证）：

| Artifact | SHA-256 |
| --- | --- |
| CG loan-observation test | `3f5f55a55a8ad5655965175431dfcdb63a170930630a8f2218de02ff84bd4cef` |
| CG default test (两轮同一) | `66e5c8134f33d32097d3f558c8a4759ac6e9e2f16c749175c84a2a963cefb776` |
| default kovenc non-test | `3096fff3dc7520cde0c98f55bb934850cae0590f2201aa445047702d319a1d42` |
| default native_cli test | `807e08fd70e5809ded118458e4ebcba9a46b32ff841a4ababbe7ae1fb9c88111` |
| CLI project-route-observation test | `d346e961be31fae2551c5f6e76a4c069a1bb31bb6173ff34d425647b046a0597` |

| 实际精确 selector（按两次 receipt 顺序） | stdout SHA-256 |
| --- | --- |
| `ssa::refine::emit::shape::abort_exit::tests::abort_extra_transport_replays_alias_retirement_and_redefinition` | `7a7ee8d7807d8c4c240fb621c63cdc3976e99cf7eaf1d27710fd66cfcf0744e4` |
| `ssa::refine::emit::shape::abort_exit::tests::abort_extra_transport_carries_only_the_actual_literal_root_backing_live_loan` | `a5817b8b8b15f7a306be3b9e8e06b2c41322e3bc5f8b2dec1492883aceb02e4c` |
| `ssa::refine::emit::shape::abort_exit::tests::actual_abort_shape_retains_original_literal_owner_across_both_arms_and_join` | `025e6d8cb512e6a01368e36557e79c6045d7f52b9bf0efc076a14387109e3738` |
| `ssa::refine::emit::shape::abort_exit::tests::long_alias_chain_is_one_current_generation_not_many_exit_columns` | `e14e8ac8aa9ce88794d9158ae223c5be64425de2c7c29320c6c4678b0c241b61` |
| `ssa::refine::emit::shape::abort_exit::tests::actual_abort_join_keeps_common_incoming_owner_before_alias_deduplication` | `f03e3e8c6e5ae7ce67b1887b768bbdbd5356daafd1404d363dc0915563208547` |
| `ssa::refine::emit::shape::abort_exit::tests::common_transport_deduplicates_only_names_equal_on_every_actual_predecessor` | `b022787a854abedd203dc679831cffc73c3a4af992438a0147d0e3fe266fb26d` |
| `ssa::refine::emit::shape::abort_exit::tests::actual_abort_join_keeps_two_original_owners_not_conflicting_optional_alias` | `9588dd865f01384e61f014d3b81ae3cc18fdb200f70c7520a44ac0441406d6ca` |
| `ssa::refine::emit::shape::abort_exit::tests::actual_preserved_intermediate_abort_edge_retains_common_original_name` | `06ef13e98775b7cdedde619381c507cdbc4068a0533f986f6b572d36bd191209` |
| `ssa::unit_lower::compatibility_census::canonical_std_graph::v1_result_join::v1_1502_local_result_join_strict_verified_regression` | `0792dcd824b9c13caecf5daf30aa748b26bdc0b82f10889e38b2ac7ca38397e6` |
| `ssa::unit_lower::compatibility_census::canonical_std_graph::v1_string_terminal::v1_1490_string_conditional_terminal_strict_verified_regression` | `4ce7d65a5956494a5f0a461afb29cff5dd651959c21e2e20eca64157979499a4` |
| `v1_join_terminal_regression::v1_1502_original_result_join_checks_builds_and_preserves_output` | `8d3a852e9ad4e5354dfc5598632311b1c68de2ce8892076b9519132a0d51a5ee` |
| `v1_join_terminal_regression::v1_1490_original_string_terminal_checks_builds_and_preserves_exit` | `c39c32e5761a9023aa490192e8bdca4e2c317150935905dc6630daaaeaafd43c` |
| `frozen_project_routes::grouped_prefix_while_return::original_grouped_prefix_while_return_observes_same_object_native` | `0a8cb17dd254a0c5fb4b006b43ca63fcb7fe2278e5d0b31c7287de27e7836179` |
| `native_tests::return_control_tests::grouped_call_argument_while_return_uses_the_same_prefix_owner` | `dfa89579e5193e616422e7002cac893604187c1ad307ccc8f0061abe147bf599` |

本节只签收固定树上述有界实际测试，未重新执行历史其他组、最终全 corpus 或双宿主 CI；保留未核销合法及生成消费者，不关闭 SPEC-0341/D10，不改变 Guide/Spec/ABI，不等同于已推送或 main 合入。


### 2026-12-29：V1-1501 terminal lexical borrow 与 D10-R14 nested Continue oracle

本地固定候选 `164009e75a15f979f1059a37db7f745883fb4ee2`（tree `980ffc59b0d02a5eb903695fc26ab3cec43c7de7`，direct parent `a323217b608a42f41f73123c23e690f73731892b`，official base `a7bb50f6a797bbff9e1d35fd6d52c0c97bd6650f`）。
完整保留 `c8ff9ee984003559ea6d25ff56f51737d36a5eb2` 上次追加的两个独立 receipt；本轮 runner exit0，只实际验证三个 affected selector（2 CG feature、1 default native_cli），不重复计入历史14个测试。

- V1-1501 原 direct472B SHA-256 `bccbb0a22993eb1afc0ebb15a445b14d99c2e408be681a50d7c9b2dac95be387`（package484B `954f8171f27c407332f08e969e3c6812d33ba26ecc8e5c131a6cb609e38ff3b8`），hoisted alternative468B `4b66e081771f5999b56d968f49b6c10b684b116dad82e2c8aa73df6cc90da0cb`（package480B `8a057c542f0a8733e872bd94962897939c88e62fff46616f583d5c187b29735b`）。
  旧 direct 实际拒绝 `read(0)?` 的 branch-local stale Shared binding 修复：本轮四布局 actual propagation predicates `[true,true,true]`，pending `(0,0)`；真实 true Return 已形成并结束的 lexical child 只退休 builder state，不合成 End；hoisted 外部借用真实 Err/ControlTransfer End 保留，incoming Shared Node 不析构。真实 typed/ownership/physical oracle 及 SSA/LLVM 全通过，read/collect/main 合计12 authoredR/0C/0U（四布局），非全局或同对象 Project census。
  正常 default non-test kovenc 实际 check/build/run 四原例布局，精确 stdout `3\n0\n`、exit0、stderr 空；测试使用实际编译出的可执行程序，未重新执行无关 native suites。
- D10-R14 原 nested Continue：两布局真实 default Refine 函数各1R。记录 inner header block4、Continue backedge block8、inner exit block7、outer exit block3；source-authenticated inner true edge 经唯一无条件前驱链回 inner header，不是 outer backedge。
  对两布局真实 Function 的 inner-if `when_true`/`when_false` 完整 edge（含 arguments）交换；同一 ordinary verifier 明确接受该语义变异；同一测试专用 `exact_continue_backedge` 源绑定 oracle 拒绝交换极性；恢复原完整 Function 后普通 verifier 和同一谓词再次确认完全相同 backedge。上述变异断言实际随该测试通过，不是另一个模型替代。此次仅增强 oracle，未移除强制 wrapper 或迁移其他路径；无原生 nested Continue 执行宣称。

证据 `e23-164009e75a15-actual-20261229-080215`，identity SHA-256 `0fa6f9610ec0c79fe32a45d8204da327e298783450ba8d591e9f3fa12c018abf`，results `08582e950520667421a301d57b4a3966e54dd9980cf8d225cfd81a3dc98e5c00`；10行20个 stdout/stderr 散列全部复核。
CG feature test artifact `24399d08575abb7e35493bd45f2b24040c3de595226de983ae779e49ddf49ad0`，default kovenc non-test `05493f7bb2c36a12aa91caa45cb49e573dd7ecd96858765064958d44c99b99ee`，default native_cli test `5e4c03e87e4b4878626df0d214fe8f94a1acb4ff9914c122ae0649a4d44c3e91`（真实 retained 文件重算、唯一 Cargo JSON source/profile/features 认证）。两个编译、两个列表、workspace all-targets check、affected default/feature strict Clippy 全部 rc0。

| 本轮精确 selector | stdout SHA-256 |
| --- | --- |
| `ssa::unit_lower::compatibility_census::v1_borrow_try_1501::v1_1501_branch_borrow_try_strict_verified_regression` | `7037d2de423a88da383d07705f571500bcdf85320347307a8f9c040b722444de` |
| `ssa::unit_lower::compatibility_census::nested_while_break::nested_continue::original_nested_continue_reports_actual_default_route_and_inner_header` | `7243dec58b2ffad59ccac676c5a23337357909c1ef3bc9f1783cf8f7d3497939` |
| `v1_borrow_try_1501::v1_1501_original_branch_borrow_checks_builds_and_runs_both_entries` | `63eab57ae736d13baaac2329813edc4483e72318cc664c38dbe0100c117a0ec4` |

三个 selector 各1 passed/0 failed/0 ignored，runner stderr 全空。只确认上列有界真实路径/验收，未全量 corpus 或双宿主 CI，不关闭 SPEC-0341/D10，不改变 Guide/Spec/ABI，未推送或合入 main。


### 2026-12-29：D10-R14 nested Continue 旧重复测试退役（list-only）

本地固定候选 `5347f77bc4daa65a40b80177159b31cb47107b82`（tree `f9cb20263d895d5aa74cb46fe06b06467762e5d0`，direct parent `164009e75a15f979f1059a37db7f745883fb4ee2`，official base `a7bb50f6a797bbff9e1d35fd6d52c0c97bd6650f`）。
仅删除 `unit_lower_loop_tests.rs` 旧重复强制测试完整73行。此前 actual164 两布局源限定 modern 语义及 verifier-valid 极性变异/恢复证明仍为历史有效证据；modern blob `45ba86556eca47b02bcf236bd657fd948d550f21`、原 fixture blob `db52b3222b8facc3977ea8704902c537c32961ab`、相邻 nested_break 不变。
本轮 `git grep -n with_per_family_lowering\(`（crates literal call spelling）**44→43**，其余旧消费者保持，不关闭 SPEC-0341。没有本轮测试重执行：只 fresh default CG test compile、loan-observation feature CG test compile 及各自真实 `--list`；四个 gate rc0/runner exit0。

| 精确 selector | 两种 binary list 各自计数 |
| --- | ---: |
| `ssa::unit_lower_loop_tests::nested_continue_targets_the_inner_while_header` | 0 |
| `ssa::unit_lower::compatibility_census::nested_while_break::nested_continue::original_nested_continue_reports_actual_default_route_and_inner_header` | 1 |
| `ssa::unit_lower_loop_tests::nested_break_merges_with_the_inner_false_exit_before_outer_return` | 1 |
| `ssa::unit_lower::compatibility_census::nested_while_break::original_nested_break_reports_actual_default_route_and_inner_return_merge` | 1 |

证据 `d10-5347f77bc4da-actual-20261229-081121`：identity SHA-256 `6e82eb45f6ae051ba9ed4c76c1f72537c6087bd81812a1c4004be452f0a1c29a`，results `e613759836327d5e8ca2b2f4d436839a0046661679f58a2fbdcb7a76237b4769`；4行8 streams 全量复核且独立重数两份列表。
CG default test artifact `0e50c916e3ebee0060edb8e0d31797c7cf47d941bd77c4bb9fd86611e171e53e`，feature test artifact `0902e70a253c03771ba40524ab3a7cb9985703209296baf23e5fe91f64835c7b`，唯一 Cargo JSON executable/source/features/test profile、retained 文件散列均复核。
两份实际 list stdout SHA-256：default `b7d58db6c089def0a5b14e21e91f5260b327bf15fd12a58dd382a5bff0aa55a2`，feature `76471929c7099b0db0ebb180434779b75618ba50b8d9f3413df32de3857c8c7c`。
此记录只签收已被历史 actual semantic oracle 取代的旧重复测试退役与当前编译/list；非新运行时、全 corpus 或双宿主 CI 验收，不改变生产代码/Guide/Spec/ABI，未推送或合入 main。

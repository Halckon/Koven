# E2 所有权契约核销清单

> **性质**：非规范回归索引 · **状态**：in-progress · **读取时机**：核销 Unit 所有权回归时 · **唯一真源**：本页的待核销所有权契约

早期对账基线：main `dd519fc3`（#917，Guide v0.96）。语义依据为 [Guide 10](../../docs/guide/10-ownership-borrowing-drop.md)。[E3 清单](../refine-extended/coverage-checklist.md) 复用同一份源码，另记 Refine 路由与原生行为。这里不替代 [v1 Roadmap](../../docs/roadmap/v1.json) 或 [退役登记](../../docs/architecture/unit-retirement-blockers.md)。

## 交付状态与证据边界

[#922](https://github.com/Halckon/Koven/pull/922) 已以 `3f11e1b03f74b67e717d1ed6c1d4cc8e879fa207` 合入 main。
本清单在 main `aaefbdff1ed07a5c852f1713a600e56c27308ba7`（#929）复核；仅核销下表列出的有界切片。
2026-12-23 历史最终候选基线 main 为 `2d67cfb3122bba2565929ab12cfc1401dced9515`（前序 main `d11a337b` 的 #972 无本批文件交叠）；#969 已在 `6202aa37` 合入。后文本地增量尚非 main/PR 交付。
CF/LP/BR/FX/CB 有界核销见 [2026-12-24 本轮逐项核销与交付边界](../refine-extended/coverage-checklist.md#2026-12-24--本轮逐项核销与交付边界)。#988 已合入 main `bccbf1596a7032f36df519f79274ecb827d0c66a`，原 macOS Preview Independent Consumer 取消须与通过的作业分账，并非双宿主全绿；#991 已合入 main（见下节）；详见 [#988 已交付与后继验收更新](../refine-extended/coverage-checklist.md#2026-12-24--988-已交付与后继验收更新)，不重复累计下表历史证据。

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

#1000（`36b8207c`）已使用 1438–1443、1445；V1 独立分支 `6d829a01` / `f0814764` 已分别使用 1437 / 1444，#998 使用 1433–1436。为避免同号不同合同，#999 当前六项活动 Spec 改号：CF-01 1437 → 1446，LP bare Return 1438 → 1447，CB FE-only 1440 → 1448，LP bare Break 1441 → 1449，LP common-tail Borrow 1442 → 1450，held reverse 1443 → 1451。历史上文及表格证据仍标记当时所用的旧编号，所有实测 SHA 与分母不变；表格活动链接指向新号。后续独立批次 cursor / CB Refine / BR-X02 原 1439 / 1444 / 1445 暂拟 1452 / 1453 / 1454，交付前另行核号，未纳入本 PR。此次仅编号、引用、生成索引和既有测试注释/ignore reason 行政同步，不改变 Guide v0.103、语言合同、测试选择或忽略状态，也不是新的实现或验收。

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

# D10 / SPEC-0341 剩余退役消缺清单

> **性质**：当前实现事实、剩余消费者和核销条件 · **状态**：current · **读取时机**：分派 D10 独立消缺或申请退役旧路径前 · **唯一真源**：本页的固定 Git 快照与逐项验收引用；历史细节以分项证据账本为准

初始证据快照（2026-12-27 SGT 22:18）：当时已合入 main `6669b4dde0e37ebbe48917d18a278c57de62f101`（#997，Guide v0.103），以及
待合入的 [#999](https://github.com/Halckon/Koven/pull/999) head `5e92902e36835e58aa89c171416026805798b07a`。
本页是对 [Unit 管线退役阻塞账本](unit-retirement-blockers.md) 的工作分解，不新增语言
能力或 Spec 编号、不改变 [SPEC-0341](../specs/active/0341-shared-lowering-core.md) 的目标，也不接管 E2/E3、
Socket、V1 其他缺口或 E5 复审。D10-R 编号只用于这里的核销；既有 D10-01/02/03 历史证据仍用原编号。

2026-12-28 更新：最新 official main 为 `5fb316e3d810f155a04054ea477a67159670fd36`
（#999、#1001、#1002 均已合入）。本地候选沿用已复审的 R01/R02 窄迁移，
没有混入 E2/E3 后续未合代码；§7 记录 R01/R02 5/5，§8 链接 R03/R04 12/12，并单列后继 R07 九例与三 main 路由诊断。
R05/R06 后继固定 `fb58fc45` 的 12 布局实际邻控均已定位为 Compatibility（[诊断账本](unit-retirement-d10-r05-r06-evidence.md)）；后继 [Direct Unit 条件邻控](unit-retirement-d10-evidence.md#2026-12-28普通-direct-unit-条件邻控的定向迁移) 固定 c9dc 严格1/1 PASS，两布局新增8实际Refine，保留4合法Compatibility宽邻控；以下历史分母不累加为当前全集。

## 2026-12-31 · 当前主干剩余核销（优先读本节）

固定历史核对基准 official main `5fad120a5ee3efdf84c4a8d9c311365d62d73e1e`（tree `13425ddc9e24f8f3a0c4b23910ba457c41c81e2c`，#1026 已合入，#1023 已先合入）。本节对账实际 Git 源码与已有回执，不重新运行编译器/测试/CI；以下历史 §1–8 不改写其原分母。已消缺原例不另派开发；若存在局部剩余，以精确源码而非整条老 R 行再开工。

**该次历史验收所依据的 official main `6f78252494924d755a0f8bbba8418d08ebb7c19d`**（tree `26ac46b7cd3edae27a5e18a9a47f1a7d8321dca4`，#1030 仅 SPEC-1595 草案/文档门；此前 #1029/SPEC-1594 引入 FileSource、标准流/环境查询及 Guide v0.107，#1025/#1027 引入 sha2、enum payload Elvis、FileSink）。隔离候选已合此基准并完成下列定向本地复验；验收当时未推送、未合入 main、未有此候选正式 CI。后继正式交付以本节 #1032/#1036 窄合同状态为准。5fad、96583d 及下方各独立树仍是其自身固定历史证据，不回填历史分母或主张全局退役。

### 实际证据与当前剩余普通消费者

- #1023（main `9d6c1adc6`）推进原 grouped-prefix、nested loop、cross-file value If、nullable Map、constant 和旧入口回归迁移；#1026 又清理 16 个 dead test alias（55 行），Rc 正例归入普通路径，R06 窄双输出迁移、CF-X03 ordinary 接入与 BR-X04 **私有**观察合流。合入不等于重跑所有历史回执。
- Rc `14163d8e1f71` 定向 1/1，四个 original presence（normal/break/continue/return）各 inspect/readResult/entry = 12R/0C/0U，有实际 branch/owner/cleanup、SSA/LLVM 及变异证明；回执 `e23-p0-d10-focused-14163d8e1f71-actual-20261231-131117`，identity `f642144d3d44fc0b57f2fd3fa9e7a9082e37c0858d17a75581aa16110f99e610`，results `2e4d0acf7a71f05e966ec08ffec611f2ce540cc5af771de81ca5e678c7985f8d`。后来 `16c7b706` 去掉唯一重复 forced 正例；`0b593d32` 合流实际2/2（Rc original + BR private native），不是 BR 普通入口。本轮不再把 Rc original 或已经消失的旧正例列为待开发。
- #1026 精确 head `592fca760b9ca4ad398eab1b3fb9df0c712b5495`（tree `833eb42ee677b0f9c2a8a13a54ad548c0758ce8e`），定向5/5：CF 普通/feature 证明（四个合法替代仅行为/Basic 合同、两个 L0131 保留），R06 两 CG 与同对象 Project（4R/0C/0U）。回执 `e23-p0-d10-focused-592fca760b9c-actual-20261231-142432`，identity `1567ed5ba7958a164afc3f6f49ab5ba2a61baa98487cbade74088f6a0f3b2bc2`，results `ac12bdafe276321b5dee6da9ad8b0dc756294c2e5abd0d626aebb224aa0f2847`。#1026 PR Code CI 的 macOS D10/E2 作业取消，汇总因 abandoned 失败；用户批准先合入后 main 补验，不记双平台全绿。
- R07 原件回执再核对：三个曾记为待观察的原件在固定 `b516355b2af4eccadec0dbaa1c5bb2275264144b`（tree `7fa8210272ac0882f1a368b94f16d9ad428c1309`）实际 same-object Project 正常运行并记录完整 route，`loop_list` 1R、`borrow_try` 6R、`builder_capture` 8R，合计15R/0C/0U；三个 selector 均 `OBSERVED`（rc0）而非严格 route gate。回执 `e23-p0-d10-focused-b516355b2af4-actual-20261230-224413` identity SHA-256 `bec92b0f8f34e7b9989985d8d4f6f95fa11146cc6b50c2bde5a606591d0be676`、results `f86cf149c18a199b4d81827abb94a8e126b219b2f7adc26ec3b31f9b7d5ad33e`；三份实际 stdout 日志依序 `b83d7fa9da2f17c23305605bda4dc398c962d88a6823cecc2cd75f8b0b2f4fdd`、`b1934002c0c1fa237de30f4761988cafa6a1335ee774caa1ea6d1b9963c66e16`、`f2147b4c5f0a9b8199ab9284348dd8fe4202916eb39eb1631513db09911cc5d5` 均重算一致。上述三个原件和专用观察器在 b516→5fad 无差异；通用观察器及生产变化未重新验证。不重复新增或运行这三条，仅在真实相关变化时补严门。历史 `667e48a9` 的另三原件 borrowed_return/map_field_read/nested_builder 实际 2R/2R/8R（另外同原件 `fed4736e` 不重复计数）；`b0b83449` 原 nested_key 实际3R，仍各自分账。原已存在的 parenthesized 邻控 `println((p.value))` 已有后继独立本地观察（见下），不与这三个原件或历史分母相加。
- **2026-12-31 后继本地合批（验收当时未合入 main）**：固定最终源码 `42f60de4330138051537b5f64693d1e124f09817`（tree `f51d965e0c5275e44136c44702a6669a8b3985b6`），实际分阶段、分树去重的验收谱系共 68 个唯一 selector（FE 14、CG 37、CLI 17；包含 R07 观察项），不是在最终树重新完整执行 68 次，不等价完整语料或双平台门禁。最终树实际执行 CLI 17 项（rc0），其中 R07 [精确同对象 Project 观察器](../../crates/lang-cli/src/frozen_project_routes/v1_spec1424.rs) `frozen_nested_key_parenthesized_adjacent_actual_project_routes` 的 `read` 实际 C、`show`/`main` 实际 R，共 **2R/1C/0U**；同一对象 7,680 字节、实链可执行 35,512 字节，stdout `A\n` 恰 2 字节且逐字节相等、exit0。该树的该项是 **OBSERVED**、不是 route closure，当时合法 `read` 回退待迁移；后继局部实际核销见下段。回执 `e23-runtime-retest-42f60de43301-actual-20261231-203052`：identity SHA-256 `86f7c5f4621f159c0a1718bf84ac0786215f63e549125be417f41f37a1d58b55`，results `9bed1b587900bc9e0382c98a8dca3553b4a46679d2cee928b14d55c4838bf1e6`，单 selector 日志 `1b5e8b9053369e5d2971f9baa731b96c33fe855c79eca25175ffd7f93dbe5867`。原 raw 242 字节 SHA `90121ea99d9348cb59d809161ed19085ca9f44b5103bcf226147b51dd33c572e`，实际 Project 源 SHA `ac9c934833329a93d65677f653b46cb90563474081724d67099f984a63bfabfd`，stdout SHA `06f961b802bc46ee168555f066d28f4f0e9afdf3f88174c1ee6f9de004fc30a0`。
- **后继 R07 精确邻控本地实际核销（已随 #1032 合入，不是全局退役）**：固定 `267f05e0dbeb8c69fb0c0c2ac23565601719e513` / tree `d55382c7d0de32fb5b68cad3aab13334ced7b34f`，FE 实际 3/3：精确普通 expression body 与重复 projection/source 负控，Block/嵌套显式 return 真实 token 不发布 End，16 个真实 grouped candidate 分属两 source 一次 Unit index、16 个实际 End，以及旧 imported temporary print；回执 `e23-mbc01-r07-267f05e-actual-20261231-213350` identity `ae9be30292039f6186ab65a7ecc442f5c3c47abafeb1ec4d30fffbfdac8be073`、results `e7ede91f1152714d93254e366ab95a2d2c6db37bfa0906159e06ea53d5e4e95e`，两个新 selector 日志 `e4cdcc2893243cb3a0e921d0bd76b2103cdf13474d923642821972a67b117454` / `7ca3f8f955e2547fc72ca809ddcd8a1d026eac35a597471452e9dc5bb8dd28aa`。实际 CG 编译失败另账。后继 `3cbd75f1f79769a2377435b6431222f8e609472e` / tree `07c14ab3ee8ac57d56b2ed0402752648ee9703b1`，同一 raw 242B 与 Project 原 SHA 不变，CG 严格两布局 6R（read/show/main 各 2）、真实独立 outer Shared child/Print/End、无 incoming End/Drop，SSA/LLVM 与 grouped Block 负控通过；实际 feature Project 1/1，完全相同的三个 emitted actor **3R/0C/0U**、同对象 7,680B→35,512B、stdout `A\n` 2B exact/exit0（日志明确不主张全局 route closure）。回执 `e23-mbc01-r07-3cbd75f-actual-20261231-213734` identity `8dbe23334d34e2099ef50be524ebc1b6848f07bccb6599a0caab7cf983841194`、results `9f54505fcb9fb0624d424055b954766a2917840d96de64c063383986cd417d5a`、CG `2c164f5c437992c31107a088a517ecfd9098e5e8cdb0d88fdf6e41adedec7c27`、Project `46f41d6cc1da77b24b4bbd9c04661a2568a8c9fcc9d5613d50780e03fd8cb02d`，原始 SHA-256 已重算。此仅核销已定位的 parenthesized read 合法回退，不改变 42f 历史2R/1C、其他原件分母、强制旧测试清册或 SPEC-0341。另 [E2 MBC01 原项](../../conformance/ownership-contracts/coverage-checklist.md#p0--当前有限核销本地通过仍待交付真实缺口优先) 已有本地严格普通 Refine/双入口原生分树实证，D10/R08 复用，不重复开发；上述验收时均未交付，R07 精确邻控与 MBC01 窄项后随 #1032 合入，不能视为完整 main CI 重跑。

- **2027-01-01 基准定向验收（验收时本地未交付；后继 #1032 已合入）**：固定本地 `d95692eea1f8fdc349a9b12e05d57b9718204d78` / tree `1963bae5a29535d06ef48388c9a6b9def66c5097`，基于 official 6f782。R07 同一 parenthesized raw 242B、Project 和 stdout 三 SHA 仍与 42f/3cbd 完全相同，真实 `read`、`show`、`main` 分别为 (0,0)/(0,1)/(0,2)，source-qualified 实际入边 `show→read`、`main→show`；同对象 7,680B → 可执行 35,512B，stdout `A\n` 2B exact、exit0；实际发射 3 个、**3R/0C/0U**，观察器 rc0、日志声明不主张全局 route closure。回执 `e23-final-d95692e-actual-20270101-005427` identity SHA-256 `0ffca7af4bd9d2a9d10f1e202d425f099117fdaba405394576765c7f505629b3`，results `95169dd09ba7be1c94ef4741ddb2e848cf0b5b1efe705ba57e89842a32736c78`，R07 日志 `84b7126bfb695fce8f2269e8ea6e26801c7ef7981fd6be430caed1f65d26ba2a`。前序同基准 `e6aa14998f144adcfddb37fe7ba4826bfe6504b7` / tree `e9d1c209ab90b759818bbc6ff74056890ed3330f` 的 R07 严格 CG 双布局也实际通过；回执 `e23-final-e6aa149-actual-20270101-004151` identity `d632ca17ccc1292f813a77bcb1d2ed5156763e0030060bada46f75361ffba27a`，results `7606a786c7af0c9006b5b74baebca69e0d18bfabaf2ce6be94c22bdd919bfa97`，R07 CG 日志 `3270ec0cceca0a092402821bd859985ffbe7006daee08f6165f96666deb6b83d`；从 e6aa 到 d956 仅 VPL source gate 与 VPL 测试修复，不改 R07 自身路径。此一 R07 邻控实证不累加到历史15R 或冻结13，也不替代 R09 完整 ordinary/generated census。
- **本批窄验收及未核销边界**：d956 实际 CG 7/7（default 5、feature 2），非测试库 check rc0、无警告；CLI 13/13（含 VPL-01 五种窄原生形态各双入口、bounds/负控、#1027/#1029 FileSink/FileSource/enum Elvis），标准源需求登记 1/1、上述 R07 Project 1/1、registry 2/2。e6aa 上 MBC01/MBC02 及 R07 严格 CG 通过、Map 与 writer 原生五项通过，随后 VPL 原生失败保留原回执；d956 修复后实际重跑剩余，两个固定树的 native 去重 18/18，并非 d956 上全量重跑 18。E2/E3 本地逐项由[所有权合同清单](../../conformance/ownership-contracts/coverage-checklist.md)与[扩展 Refine 清单](../../conformance/refine-extended/coverage-checklist.md)单独签收。P0-03 初始 raw direct 的 E34 为恢复标记，后继 acf3 checked host 窄 compiler-only 本地验收通过（[E2 回执](../../conformance/ownership-contracts/coverage-checklist.md)）；R05/R06/R08/R14 合法邻控及 R09 生成/真实 Project 分母仍未全面核销；R10–R17 生产/旧测试消费者审计及最终退役闸门保持不变。

- **本地依赖验收**：P0-03 固定 `c52f0699a139b9207b53cb6e565a7f770e5c644a` 严格 compiler-only 1/1（原 direct/alternative 各双 layout）实际选中 poll 的普通 Refine / SSA / LLVM 及路径证明通过；direct 初始普通 ownership 仍明确报告 `ResourceLifetime`（E34），经已存在的 conditional-ownership checked fallback 接入，alternative 无 deferred；不声称初始 Basic 已解决、更未执行无限网络 poll。回执 `e23-runtime-retest-c52f0699a139-actual-20261231-202450` identity `6f653ba149d41272e2f0b4bc7388afa53befe886abec036e4014c3cf7e1b8ed8`、results `e4412c56e669bdce426d6fc874bbc8f9e3abadf90517fbe0e2a467724bd82678`、P0-03 日志 `5e0fd3c61cb567e0081dd00c370dcad44265447a85702b52b3970db2aa362de5`。同次 TM03 四种工厂数组返回（Long/Float/String/Resource）各双 layout 严格 8/8 与资源、标量/文本邻控 2/2 通过，不再重做这组窄能力；TM02 四种 Result 临时值的严格 8/8 在固定 `7d5de860fb16a9889c3a3e1aa302517a45839f0b` 实测（`e23-runtime-retest-7d5de860fb16-actual-20261231-201415` identity `0b94e1e3452edb6eec216ea1a5d7359ce4d457705b06ad2ff484697797eb3738`、results `bdf288ac15140fe87e66e5e835aa321f6ef70ec06514a9ce5deb9f4294b01719`）；R08 的具名、计算、副作用 producer 邻控仍另列，不由四种代表类型替代。以上均是实际本地分树证据，不算 main 已交付。
- 下方 **历史实际 C** = 在标明旧树真实观察到 Compatibility；**当前断言** = 5fad 普通路径测试完整 route assertion，尚未在该确切合并树运行；**待辨** = 未有确切 route 或当前源/证据未复核。不得将合法的“窄路径邻接负控”当语言拒绝；这些实际可生成的邻控本身就是 D10 后继候选，不授权扩大其他语言合同。

| 剩余 ID（沿用旧编号）/ 优先级 | 原样与证据状态 | 责任、依赖与核销门 |
|---|---|---|
| R01–R04 / P1 对账 | 本页 §7–8 各独立树已证窄 original Refine；早期 worker/main、compound/Node 等 C 均有后继普通路径实证，不回填历史，也不重复开发 | D10 核候选实际源与 5fad 同源迁移是否已交付，已有严格证据复用。仅真实缺口再开工；依共享 owner、loan、checked/abort |
| R05 / P1 | [Peer getter](../../crates/lang-codegen/src/ssa/unit_lower/compatibility_census/v1_indexed_method_1498/peer_member.rs) 与 [numberOf helper](../../crates/lang-codegen/src/ssa/unit_lower/compatibility_census/v1_indexed_method_1498/helper_forward.rs)：原一字段一方法三原例已证14R/0C/0U；历史 `b6d8a82a` 两字段和多成员、getter/helper 两布局共8C，5fad 为同样旧断言。后继本地 `1705813` 的 member selector 实际通过，7 正例（原例、三种 public 邻控、两字段选任一字段、单字段加 literal-0 sibling）与4宽控制 × 双 layout =14R/8C；`acf3fbf` 修正 helper 测试中 sibling 输出的 L0084（先具名绑定再 interpolation，非生产修复）后实际通过，4正例与4宽控制 × 双 layout =8R/8C。均为固定分树 CG 实测，非当前合批全量重复运行。 | D10 已核销上述有界 getter/helper（已随 #1036 合入 166add），不重复原例；剩余 mutable 字段、三字段、两字段加 sibling、sibling 非既证 literal-0 等合法 C 邻控先辨具体缺项；主实例、实际 field ordinal / FID、同 incoming Shared loan、无 incoming End/Drop 及 SSA/LLVM 维持，不随意扩大 generic/可变/逃逸 ABI。回执见 [TM 专项原队列与补验](../../conformance/ownership-contracts/type-mode-family-coverage-checklist.md#2027-01-01-当前串行验收增量仅实际切片) 的 `e23-next4-main506cf-1705813-actual-20270101-083608` / `e23-next4-acf3fbf-resume-actual-20270101-085909`。 |
| R06 / P0 | [nonempty prefix](../../crates/lang-codegen/src/ssa/unit_lower/compatibility_census/r06_projection_factory/nonempty_prefix.rs) 的 `nonempty_false_prefix_wider_neighbors_follow_actual_spec1563_route`：#1026 已证 literal false 双输出与 SPEC-1563 interpolation；后继本地 `1705813` 的三输出严格物理 selector 与七形状 × 双 layout 邻控 selector 实际通过，3 种 R（interpolation、双输出、三输出）合6R，4种 C（true-header、dynamic-header、四输出、ordinary-call）合8C；`acf3fbf` 三输出同对象 Project 实际4R/0C/0U，stdout 5B 精确、exit0。旧双输出及本地窄第三输出不重复开发，不累加旧历史分母或称本合批全量重跑。 | D10 已证窄第三 literal output 已随 #1036 合入 166add；历史 9fe7 四/七输出有限同形当时尚未实测；37fa/041222 四输出、重复七输出、旧三输出及 wider 邻控实际 CG 通过，四输出同对象 Project 4R/0C/0U、`same\n` exact 5B exit0，非全局迁移；true/dynamic/ordinary-call 边界不自动扩展。先证明具体源码/实际 route，保持 condition/effect、provider source、exit、真实 End/Drop tape；回执同 R05 所列两固定分树，不能据此退役普通 Compatibility。 |
| R07 / P0 | [frozen V1 Project](../../crates/lang-cli/src/frozen_project_routes/v1_spec1424.rs) 仍有实际 `loop_list`、`borrow_try`、`builder_capture` 观察器；#1023 变更了原件/覆盖；上述三个原件已有 b516 的15R/0C/0U OBSERVED（见上）；[后继回执重核](unit-retirement-d10-r07-evidence.md#5-2027-01-01-历史选择器补对账) 确认现有 `v1_batch27` 原样 14/14 均有分树历史同对象实测：2b5f 九例57R、f821三例19R、9ca两例9R；不重测这些原件，不与冻结13或当前树全集相加。只对其他真正未覆盖 V1 源补验 | D10 路由普查；V1 owner 原程序和实际缺陷，E2/E3 真合同缺口交其原 owner。不重跑无关已证原例 |
| R07 · nested_key / P1 | [SPEC-1424 原件](../../crates/lang-codegen/src/ssa/unit_lower/compatibility_census/spec1424_nested_key.rs)：历史 `0d7eff5c` 原 expression 6R 普通、真实 Project3R、stdout2B；相邻 `println((p.value))` 两布局历史2C；5fad 旧断言仅不获新 lane、SSA/LLVM 成功。旧本地 `42f60de4` 同对象 Project 实际 **2R（show/main）/1C（read）/0U、OBSERVED**；后继 267f FE、3cbd 实际 CG 双 layout 与真实 Project **3R/0C/0U** 通过；最新 6f782 基线的本地 e6aa CG 再验与 d956 同对象 Project **3R/0C/0U** 实测，见上 | D10 此 parenthesized `read` 局部已实际核销，已随 #1032 合入 `811f490f`（[E2 交付及 CI 分账](../../conformance/ownership-contracts/coverage-checklist.md)）；保证实际 child loan identity/Print/End、无 incoming formal End/Drop 及同对象输出与入边。不重开本窄形态，不等价 R07 全体或 D10 退役 |
| R08 · N08 / P1 | [普通 Result 临时借用](../../crates/lang-codegen/src/ssa/unit_lower/compatibility_census/n08_main_temporary.rs) `scalar_string_result_unproven_producer_operands_stay_compatibility`：历史计算实参、具名实参、副作用实参三形状 × 双 layout 曾为6C；后继本地 `1705813` [具名 singleton 严格测试](../../crates/lang-codegen/src/ssa/unit_lower/compatibility_census/n08_named_singleton.rs) 原 `single(x = 5)` 与改名 formal 两布局4R（实际普通 SSA/LLVM、End→Drop），FE 精确形参及错误名称拒绝控制通过；八形状邻控（计算/具名计算、具名负数/零、多参数具名、outer named、普通/具名 effect）× 双 layout =16C，真实普通 SSA/LLVM；计算与副作用原例仍 C，错误名称不是合法 C。后继 `acf3fbf` 原具名变体单文件/Project 原生双入口通过，非改名 native 声称；回执同 R05 两固定分树，具名窄迁移已随 #1036 合入 166add。[prepared Result](../../crates/lang-codegen/src/ssa/unit_lower/compatibility_census/result_temporary_borrow.rs) 有 computed producer 旧 C 控制，不能与普通分母直接合计 | 原 E3/TM02 owner；普通实际 route+producer/call return/temporary End→Drop 单独证明，旧静态 receipt 缺失不等于非法。先核真实 route、准备路径不替代普通证据；TM 能力替换专项另账：278 已实测 String 条件原样/改名 caller 与 worker R、原样双入口 native；explicit 两者 C；abf9 反向 worker 双布局 MissingFact 于 SSA 之前（历史诊断 PASS 非合法编译成功），后继 cb9062a1 本地严格 String 反向 worker/caller R/R、SSA/LLVM 与 b→a 物理清理、原生双入口输出精确通过，反向 Float 双布局实际 R/R（严格仅 worker，caller 路由观察），原窄缺口实测核销待正式交付。b7e00a explicit String 双布局历史实际 C/C、Float C/R，SSA/LLVM 合法；后继 963b633 两种 exact explicit worker 双布局实际 R、String caller C、Float caller R，两个真实 return point 的 opposite owner 清理/Float 无物理 Drop、普通 SSA/LLVM 与双入口 native 通过，待交付；历史 String explicit caller 合法 C 不是原生失败，后继35ea/同树6d4 原样双布局、改名 memory 已实测 R/R、SSA/LLVM，其他定向/邻控/native 为当时未完成；37fa/041222 后继原样单文件/Project 原生双入口实际通过，stdout `left\nright\n` exact，详专项实际增量（不据此声称全部相邻形态已验）；TM-X03 两布局原 B7 FE clean/独立辅助 handoff、pre-route borrow marker UnsupportedNode 为历史；35ea/同树6d4 当时只合流及编译，6ea 实际唯 auxiliary CallReturn drop 首拒；e26/051556 strict 双布局、051910 双入口 native exact 已通过原窄合同。另 eb684 TM07 具名 Long/Float 四布局历史 caller/callee C、SSA/LLVM 已验证、无 named receipt；后继 7b3f 已实际核销窄原样与改名 R/R、Complete3、物理 cleanup 及 observer-off 同产物无 receipt（11/11 selector，未运行 native，窄实施已随 #1036 合入 166add）。均见 [同一专项回执](../../conformance/ownership-contracts/type-mode-family-coverage-checklist.md)，不是 N08 剩余宽 producer 的自动核销。 |
| R14 · grouped consumer / P1 | [grouped_prefix_while_return](../../crates/lang-codegen/src/ssa/unit_lower/compatibility_census/grouped_prefix_while_return.rs) `original_grouped_prefix_consumer_reports_actual_first_gate` 历史两邻控：两次 println；额外 Boolean 形参（两布局4C）。b7e00a 原单输出控制/两输出严格 CG、native 及同对象真实 Project3R/0C/0U 实测通过，原两输出精确 stdout `outer loan\nouter loan\ndone\n`（27B、exit0），待交付；额外 Boolean 形参仍独立合法 C，原单输出不重复迁移 | D10；先实际观察而非只看 family，保留真实 incoming Shared 借用与返回前缀、输出/effect 顺序、owner/abort |
| R08 · 合同依赖 / P0 | P0-03/04 条件资源、BR-X04 普通借用、RCB08 stored capture 与 TM01 由原 E2/E3 各线独立承担；#1026 BR 私有证明不是普通生产覆盖。P0-03 初次 raw direct E34 保留为恢复标记；后继 acf3 四实际 checked host compiler-only 门已本地通过，该 compiler-only 窄实施已随 #1036 合入 166add（不等于 native/object/网络或完整 D10）；TM02/03 已有本地分树严格双 layout 8+8 与 TM03 邻控 2/2，不再重复这些窄形态，窄实现已随 #1032 合入 811f（见上） | D10 消费既有交付证据，不复制 frontend/codegen 实施；仅在对应合法路径严格闭合后纳入 D10 census；视 E2/E3 逐项台账状态区分本地通过和 main 交付 |
| R09 / P0 | 普通/生成 emitted inventory 仍未知全集；历史276/530/冻结164各为独立分母。八种 `ProjectSourceRole` 至少各有一次历史实际记录，见[回执补对账](unit-retirement-d10-r07-evidence.md#5-2027-01-01-历史选择器补对账)。历史五个 named emitter 提前返回的完成事件边界中，local nullable named run 修复后 e26/051556 同对象 4R/1U，死 seed thunk 仍 U；其余四边及整体分母尚待独立真实验收，见[专项证据 §6](unit-retirement-d10-r07-evidence.md#6-r09--专用发射完成事件边界只读定位尚待实际观察) | D10 真实 Project 同对象逐 ID/role/source＋入边，普通与 generated/未知/拒绝分账；不将缺事件或未识别函数算 Refine |

R09 的五个专用发射完成事件边界与 local nullable 原样 3R/2U → 4R/1U 实际补账见[专项证据 §6](unit-retirement-d10-r07-evidence.md#6-r09--专用发射完成事件边界只读定位尚待实际观察)，不将源级定位当作实际路由。

2027-01-02 T02/T04 五实际普通/负控/两 native selector PASS（37fa/041222），本批只移重复强制壳及原已证 direct Unit 正例改普通，未退役全局 Compatibility。R08 explicit String 同候选双入口 exact，X02 Long、L02 String 和 GDS010 Queue 仍有实际 C（详专项），历史隔离候选的 X04/Result-Elvis 失败研究回执保留；当前恢复 780c/054538 实际 Resource 双布局物理/SSA/LLVM 通过的 corrected ignored X04 诊断（未运行 native），String override 仍 C，同回执 X03 五相邻边界实际通过；仅 Result-Elvis 失败研究诊断不在本批；上述 780c 时点尚无最终候选实际重跑；后继交付树 `b694857e`（tree `db581471`）在 `e23-delivery-b694857-default-actual-20270102-061705` 完成实际默认 `lang-codegen --lib` 串行全集 4,739 passed / 0 failed / 196 ignored / 0 filtered，rc0，日志 SHA-256 `b4d0f651627ec619b382cc8c9aedba0de6cc123cc96d6e6b3fa03dc5d22707b9`。#1048 后继 `05a5edfc` 为 CI 修正后的不同 tree；该旧分树回执不证明新头已重跑默认全集、ignored 或双平台全验。私审时 F6/Kernel 已通过，主 CI/E2 shadow 尚未结束（固定观察时点，非最终状态）。以上不是新语言演进清单，也不声称当前树仍恰有表中历史 C 数总和；源级断言与真实运行严格分开。任何相邻旧合法 fixture 未实际报告 route，先登记待辨再决定是否消缺；不为凑条目重测既有证据。依赖先后：R05/R06 等已经具体定位的合法路由与 R07/R09 分母完善可并行，R08 由对应 owner 完成；R10–13 生产调用边、R14–15 旧 oracle 接续，最后 R16–17 退役/验收关闭。

### R14/R15 · 当前强制旧测试消费者清册（33 直接调用 / 20 文件）

在上述 5fad 实际源码 `git grep -n 'with_per_family_lowering(' -- crates/lang-codegen/src`，不计间接包装/函数定义，#999 的45/26→33/20；d956 本地候选同口径再次检查仍33/20，#1023 的34→#1026 的33 是 Rc 正例迁移减1，剩余是实际比较、旧边界/拒绝、故障/观察控制，并非33个合法生产 fallback。以下路径相对 `crates/lang-codegen/src/`（固定 5fad 起始行），每点仍需替代或确认退役后的故障/拒绝语义，不能按数量直接删测试。

| 分组 / 计数 | 文件与行 / 当前职责 |
|---|---|
| T01 · 3 / 2 | `project_route_observation.rs:629,638` 双向嵌套 observer 拒绝（故障/作用域）；`ssa/refine_subset_tests/scalar.rs:323` 明确 forced 控制 |
| T02 · 7 / 5 | `llvm/debug_local_tests.rs:614` 独立 DWARF 旧布局；`native_comma_when_cleanup_tests.rs:500` dead-callable native 旧对照；`native_nullable_when_tests/sibling_route.rs:68`、`native_resource_map_loop_tests.rs:674` 旧边界；`native_return_control_tests.rs:171,199,523` 普通/forced return、RHS 与实参退出对照 |
| T03 · 3 / 3 | `ssa/d10_loop_replay_tests.rs:164` loop replay 对照；`ssa/lower_frontend_cfg_ownership_unit_comparison_tests.rs:74` lower_roots 比较；`ssa/unit_lower/control/conditional.rs:593` cfg(test) 私有恢复/结构见证，不是独立生产入口 |
| T04 · 9 / 8 | `ssa/lower_frontend_resource_deinit_tests.rs:328` generic receiver 拒绝；`ssa/rc_nullable_while_bounded_tests.rs:337`、`rc_nullable_while_memory_document_tests.rs:62`、`rc_nullable_while_observation_tests.rs:239,887` parity / payload 与 string-when 拒绝；`ssa/unit_field_borrow_tests.rs:932` 双路 evaluation order；`ssa/unit_field_replace_tests/temporary_copy_cleanup.rs:31` 旧路由关闭；`ssa/unit_lower_borrow_tests.rs:193`、`unit_lower_closure_tests.rs:892` unsupported 原子边界 |
| T05 · 11 / 2 | `ssa/refine_tests/map_condition_tests.rs:389,412,536,576,624,669,717,763,831` 已退役家族的边界/拒绝；`ssa/text_extension_tests.rs:271,317` nullable String 嵌套/前缀拒绝及原 owned parameter 结果对照 |

真正退役按 oracle 的合同，不是仅删除强制 wrapper：T01 故障观察保留独立等义负控；T02 先固定旧 DWARF 物理布局、真实 native/abort、cleanup；T03 需准确 branch/loop phi、loan 后继和退出；T04 需原 source/owner/loan/end/drop 和原错误；T05 保留故意不支持及旧入口关闭的检查，不得把所有 UnsupportedNode 改作通行。已删除 nested Continue/Break 的旧路径依已有 modern source/极性 oracle，Rc original 依普通清理见证，dead test alias 仅清理无消费者的适配；不重复。旧 Single 私有 checker / lower_frontend 实际测试消费者仍保留，R15 仅已证明别名等死壳可先收缩；公开 driver 同一路由、diagnostic kind/span/label/order 不能损失。

### R10–R13 / R16–R17 · 删除闸门与顺序

- 5fad 实际 `ssa/refine/route.rs` 仍有多处 Compatibility 选择（末端 `!accepts`，161 行）；`ssa/unit_lower/planned_body.rs:661,879` 实际生产 compatibility 标志与 `UnitExpressionLowerer` 构造，尚未退役。d956 本地确认仍有生产构造 `planned_body.rs:882` 与旧测试构造 `control/conditional.rs:771`；本批不改变 R10–R13 退役判据。先维护普通/生成消费者登记，逐函数证明真实调用边空，再删仅旧 body 使用的私有实现；不要改硬错误假装关闭 fallback。
- 固定物理规模（含空行/注释/行内测试；测试名粗筛同旧口径）`unit_lower.rs + unit_lower/**/*.rs` 208文件/88,596行，其中命名测试123/51,366，其余85/37,230；旧 `lower_frontend` 七文件866行，整个模块 test-only 仍有消费者。**37,230 行是当前审计范围，不是删除量**，不与旧3.5万或其他测试累计。当前没有已确认且可立即整块删除的生产实现；shared closure/type lowering/type planning/orchestrate/provider/preflight/const/Basic/末端 verifier 必须按真实引用保留或最小迁址。
- R10 依 R01–R09 检查全部合法的 ordinary/generated route 归类（含 legacy-no-refine-entry，不自动为0），同时合法源码原输出、故意拒绝和资源 oracle 不退化；R11/R12 准确标记只旧实现和真共享，R13 双入口一致的实际产物/诊断，不另做 driver。R14/R15 可并行有等价 modern 证据的独立旧壳与 oracle 收缩，不破坏仍需的 parity、负控和故障合同。
- R16 只有通过生产完整消费者图＋测试替代门后，才分批删除 `migrated_family_compatibility`、dispatcher fallback、per-family body、test-only ForcedPerFamily 及独立 Single 旧实现。R17 最终验收：当前最终树普通/扩展/实际 V1 Spec 语料及真实 Project 同对象所有合法 ordinary/generated 0 Compatibility、0 legacy、0 未归类；实际资源、SSA/LLVM、native、诊断和适用双入口/双平台、独立架构复审、工程与精确头 CI。取消不是通过。Socket Linux FD、V1 新缺口及 E5 审计独立分工。最终才同步 SPEC-0341 / Roadmap 状态；目前均保持 in-progress。

本节只登记有限已知剩余和依赖，未新增设计范围、未启用任何 Spec/Guide、未实施或删除生产代码。

## 1. 当前结论与分母

单文件与 Project 已在生产共用 Unit 检查/编排；仍有普通 Unit 函数体在实际准入后走 per-family
Compatibility。旧 Single 私有 checker/SSA 适配器仍有有效测试消费者。**没有可确认的整块生产代码可立即删除**。
以下不同分母及确切树不可相加；合流、源级扫描或静态复审均不算运行通过。

| 证据 | 当前可确认的结论 | 未覆盖 |
|---|---|---|
| 历史普通语料 276（261 普通 + 15 生成） | `1c69` 系列的 212 源码输入（158 SSA verified、54 应拒绝）；实际观察 0 fallback、0 未分类 | 当前 main 与扩展源码全集 |
| 历史 canonical 双布局 530（31 合法、1 L0150 负控/布局） | 486 普通 + 44 生成的实际成功发射，通过 SSA/LLVM；0 fallback、0 未分类 | 不是公开 Project 真路由或 native 全量 |
| 冻结 13 个真实 Project | `11f67ccd6eae544a7785be66fb3c661d0980b506` 的 13/13 同对象、真实路由 164 Refine、0 fallback、0 未分类 | 后续新增 V1 Spec 组合与其他合法程序 |
| #999 生产切片原样定向 | `9867eda6` 实际 FE10/CG9/Project CLI8/native CLI2 和四个独立 Project 控制通过；初代回调生成观察单项失败，不能回填为全绿 | 不是 release 全量门或当前 head 双宿主 CI |
| 生成 initializer 对照（不加入冻结13） | `ce22a8f82eb7717330edbd0bebf6412d19b22595` 实际 1/1；真实 8 Refine（worker、initializer、thunk 及普通实例），0 fallback/未知；同对象 stdout `4 6 2\n`，日志 SHA-256 `ed9381a51c473190402458cbb7c328c5b2f53b491933a211c837421cb46b7e16`。修改仅观察器的实际 root_span 身份，非新生产能力 | 当前 head 的 CI/其他生成家族绝非由本例推定 |

其余原始输入/输出、证据哈希与历史保持 [扩展验收账本](../../conformance/refine-extended/coverage-checklist.md)、
[所有权合同账本](../../conformance/ownership-contracts/coverage-checklist.md) 和 [旧入口原样证据](unit-retirement-d10-evidence.md) 为准。
本页创建时只读 Git 与既有日志，没有构建、重复运行或改变生产路由。

## 2. P0：剩余合法能力与真实路径证据

状态说明：**原路由证据**指已有测试明确观察 Compatibility；**历史邻控**指旧测试仅排除 Refine 或
强制旧入口，当前未取得完整实际路由；**未验**包括真实实例未覆盖、待上游合入或独立诊断未跑。
以下列出的有限原样不等于穷举所有合法程序。每个新失败应登记真实第一门禁（FE/route/SSA/LLVM/native），不能用新增硬拒绝销账。

| ID / 优先级 | 原样或具体真实消费者 | 现状与依赖 | 核销条件 |
|---|---|---|---|
| D10-R01 / P0 | [canonical Text 邻控](../../crates/lang-codegen/src/ssa/unit_lower/compatibility_census/canonical_std_graph.rs)：`canonical_text_forwarders_reborrow_exact_incoming_loans_and_refine` 原 `worker(a,a)` 两个位置借同一个 String 根 | §6 ca048 历史 3 Compatibility。§7 独立 `5ed7e832` 的严格 CG 与真实原样 Project 实测通过：`forward` 已 Refine；`worker`、`main` 仍是有身份的合法 Compatibility。[699后继全源实测与 b7ee 严格验收](unit-retirement-d10-r01-residual-evidence.md)：历史两布局4 residual均实际family首拒；后继固定树严格3/3 PASS，两布局真实SSA/LLVM、原样Project三 Ordinary Refine/0 Compatibility/0未分类，6B exact stdout（本地、未交付） | 原样 worker/forward/main 窄路径闭合，保留两实际 Shared 借用与结束、未用第二根及逆序临时清理、相邻拒绝；不宣布全局退役 |
| D10-R02 / P0 | [companion 原有邻控](../../crates/lang-codegen/src/ssa/unit_lower/compatibility_census/companion_factory.rs)：`OTHER` 中 Q 的 companion 产生 P | §6 ca048 历史 2 Compatibility。§7 独立 `5ed7e832` 的 companion index、原 p28/OTHER 物理及真实原样 Project 三个严格验收通过；`main` 和 `Q.origin` 两次实际发射均 Refine，0 Compatibility/未分类。只核销这组本地窄形状，待交付 | 精确静态 caller/nominal dispatch/result owner，保留原 `companion\n` 输出、P0 原 p28 正对照及 unrelated classifier 边界；其它工厂组合不推定已迁移 |
| D10-R03 / P1 | [bare loop](../../crates/lang-codegen/src/ssa/refine_subset_tests/scalar/bare_loop.rs)、[compound](../../crates/lang-codegen/src/ssa/refine_subset_tests/scalar/local_compound.rs) 中额外 unused borrowed String 的非标量 signature | §6 ca048 两个同对象各 2 Compatibility 为迁移前证据。§8 固定 `8de0540a` 实测两份 f 均 Refine，两份 main 历史仍 Compatibility；后继 `0da33299` loop f/main 实际 Refine、compound f Refine/main Compatibility，CG 首份 compound 历史失败；后继 d361 CG三调用方双布局全过，69ea compound Project 两函数实际 Refine。纯标量不重复验 | 不用无关 nullable anchor；原 Borrow 形参权限、checked 计算/循环退出与 native 结果；保持旧负控直到替代 |
| D10-R04 / P1 | [owned generic](../../crates/lang-codegen/src/ssa/refine_subset_tests/scalar/owned_generic.rs) 的两个独立 Entry Drop、[String concat](../../crates/lang-codegen/src/ssa/refine_subset_tests/scalar/string_concat_return.rs) 的 unrelated owned input | §6 ca048 历史两对象 2 Compatibility 与 1 Compatibility + 1 Refine。§8 固定 `8de0540a` 原样 f 均 Refine，双布局物理清理与负控通过；Node main 历史仍 Compatibility，String main 实际 Refine；后继 `0da33299` Node f/main 真实 Project 均 Refine，CG Node subcases 后继 d361 已通过 | 实际入口每个 owner 的 Drop、非空路径与归属，返回 owned 值不被早释/重复释；先证明未回退再迁，不由 native stdout 推定生命周期 |
| D10-R05 / P1 | [named_class_borrow](../../crates/lang-codegen/src/ssa/refine_subset_tests/named_class_borrow.rs) 四组 short borrow→move／own call result、两/三 owned class 实参的邻控 | 固定 `fb58fc45` 的四份原样双布局均实际 Compatibility，签名/正文/loop/temporary/drop 已通过、family 拒绝；具体根与参数传递见独立诊断账本。后继 d361严格物理通过、69ea四个原 f 实际 Refine；[全源诊断与实际迁移](unit-retirement-d10-r05-full-evidence.md) fc7 双布局16个 actor 均 family 首拒、d05 初次1/4；caa18 两份严格物理和四原样 Project6/6通过，inspect A/C、sink B2/B3 均实际 Refine，合计10 Refine／4 Compatibility（均为 main）／0未分类；后继 b303 三 main 双布局、索引及原样 Project5/5通过，三份10 Refine/0 Compatibility/0未分类；后继314a A returned-owner main严格物理与原样Project2/2实际通过，4R0C0U；四个原样按各自最新固定树本地核销14R0C0U，未重跑同树全集或关闭全局D10 | 独立 loan/source、实际多实参消费顺序与形式 ABI、早退/L0131/L0135；依赖 E2 现行合同，不增范围 |
| D10-R06 / P1 | [routing](../../crates/lang-codegen/src/ssa/refine_subset_tests/routing.rs) 中 `array_for_nullable_text_projection_retires_children_before_dropping_the_root` 保留 standalone loop 外 Compatibility 投影控制；[factory_array_unit_return](../../crates/lang-codegen/src/ssa/refine_subset_tests/temporary_sequential_for/factory_array_unit_return.rs) 的相邻 rejected nomination | 固定 `fb58fc45` 两份原样双布局实际 Compatibility：prefixed projection 首拒 body，nested scalar producer 首拒 temporary；后继 d361严格物理与69ea两个Project实测通过，两原样合计9实际Refine、0回退/未知。不重复已核销其它 factory/held/短投影 | 原 parent/child 的实际字段、LoanId→end→root Drop 及分支/Break 极性；仅原未迁移控制启动后续 |
| D10-R07 / P0 | 真实新增 V1 组合：#995 原 12 个拟观察 Project；#997 `borrowed_return/borrow_try/loop_list`、`nested_key/map_field_read`、`nested_builder/builder_capture` | 后继固定 `2b5f1dbc` 原样 9/9 真实 Project 观察：57 Refine、0 Compatibility/未分类，原源/输出27哈希不变。详见 §8 链接。后继五例的事实以[历史选择器补对账](unit-retirement-d10-r07-evidence.md#5-2027-01-01-历史选择器补对账) 为准（旧三 SPEC-1382 已有 f821 实测），不改 V1 实现 | 逐个真实原源同对象观察，记录合法 SSA/LLVM/所有 emitted 函数实际 route，兼顾原 output 与拒绝；若当前已有同源实际证据则不重测 |
| D10-R08 / P0 | 现有 E2/E3 合同缺口：CF 跨源合流、LP 多代/多根与深层 borrowing、CB/RCB callback 组合、cursor BorrowCall 等 | 独立开发线；#999 CF/LP/CB FE/held 窄合流交付见 SPEC-1446–1451；未来 1759 系列不算主批。既有证据有待核对，D10 不重复开发 | 这些线交付前提供同真实源实际 route、physical owner/loan/cleanup 及双入口。若由 FE deferred 开始，先由 E2/E3 修复，再移交 D10 实际 route 复验 |
| D10-R09 / P0 | 普通完整 emitted/function inventory 与真实 Project 观察桥 | 旧有限归零，新跨源 DirectBorrowedInitializer/Worker/Thunk 身份独立实测；R07 已观察 PlannedThunk/Deinit，69ea独立真实 ScopedWorker 5R、OwnedNested 6R（含后继thunk），八种角色均有历史实例，当前完整可达发射全集仍需核对；本页五个提前返回边界中 local nullable run 已实际登记完成（4R/1U），余四和 dead-seed U 未核销。不能按角色、名字或缺事件推算 | 以真实 SourceUnit/SourceId/owner root/actual FunctionId/形成或调用入边和已完成发射记录，失败封闭；同 verified object/发布/链接/执行，0 合法 fallback/legacy/未知。分别统计单布局/双布局/公开 Project，正确拒绝或真实故障注入不得算 Refine |

## 3. 生产路径与实际消费者

| ID / 优先级 | 真实源码/职责 | 删除或迁移判据 |
|---|---|---|
| D10-R10 / P0 | [route.rs](../../crates/lang-codegen/src/ssa/refine/route.rs) 的 `CallableRoute::Compatibility`，普通 `accepts`、prepared/narrowed/OwnedNested 等资格；[planned_body.rs](../../crates/lang-codegen/src/ssa/unit_lower/planned_body.rs) 实际 emitter 及 per-family fallback，5e929 行857 构建 UnitExpressionLowerer | **保留**直到 R01–R09 合法路径实证关闭，从真正生产 lowering 访问图移除 fallback 而非把 else 改错误；preserve prepared 拒绝、真实 loan/drop、验收末端 verifier。旧 `legacy-no-refine-entry` 分类须独立观察，不默认 0 |
| D10-R11 / P1 | `unit_lower::UnitExpressionLowerer` 及其 aggregate/borrow/call/control/CFG/construction/container/loop_control/map/string/nullable/receiver/ownership 实现 | 逐函数真实消费边分类：仅 per-family 私有实现，在 R10 退出及无其它实际调用方后才删；`conditional.rs:771` 是旧测试构造而非第二生产入口；`provider/borrow_result/legacy_binding.rs` 需同样核消费者。用验证过的替代方案迁移共享调用，不按模块/LOC 批删 |
| D10-R12 / P1 | [unit_lower.rs](../../crates/lang-codegen/src/ssa/unit_lower.rs) 的 closure、orchestrate、constant、type_lower/type_plan、planned_declarations、provider/preflight、call_lifetimes 等；Refine 实际从 type_inputs、alternative_owned_caller、mixed_owned_wrapper、previous_pick、container_for/mixed_break 调这些公共设施 | **保留或最小迁址**；真实公共类型/源身份、闭包布局、未选臂/真实形成、常量、借用来源、ABI、登记与诊断不属于旧副本。只有对应旧私有分支无消费者才能删。不得把 Const/Basic 或共用 planner 当 Compatibility |
| D10-R13 / P1 | Single 入口、Project 入口、名称/类型/所有权 Unit 共用路径与 driver adapters（[SPEC-0341](../specs/active/0341-shared-lowering-core.md)） | 核所有生产 callable 同一 Unit 事实、入口选择/root/import/预检、const/basic 合同，错误 code/Span/label/顺序、失败原子性、无 fallback 旧 single checker。代码原本已接线，只补实际 gap，不重建一份 driver |

固定 Git blob 的物理规模如下（`ls-tree`、逐 blob `splitlines`；含空行/注释/行内测试；命名筛选 `tests`、`*_tests`、`tests.rs`、`compatibility_census`，不是完整 AST 测试识别）：

| 范围 | main6669 文件 / 行 | PR5e929 文件 / 行 | 处理 |
|---|---:|---:|---|
| unit_lower.rs + unit_lower/**/*.rs | 121 / 52,815 | 144 / 62,526 | 全部待审，不是待删除 |
| 其中测试命名路径 | 50 / 18,635 | 70 / 27,932 | 测试 oracle 分账，保留有效覆盖 |
| 其余路径 | 71 / 34,180 | 74 / 34,594 | 含共同实现与行内测试，约 3.5 万行是审计范围 |
| closure（含测试） | 40 / 12,773 | 40 / 12,788 | 共用环境/ABI，不能整块退役 |
| orchestrate（含测试） | 16 / 6,345 | 16 / 6,354 | 现行 Unit 编排，保留 |
| type_lower / type_plan | 3 / 1,090；1 / 931 | 同左 | 共用设施，保留 |
| constant | 1 / 864 | 同左 | 共用常量路径，保留 |
| planned_body（含子模块） | 1 / 981 | 2 / 1,083 | 只退无消费者旧 emission 分支 |
| lower_frontend.rs + lower_frontend/**/*.rs | 7 / 867 | 7 / 867 | 整模块 cfg(test)，见 R15 |

规模有交集，不相加，不按 LOC 设删代码目标。实际旧生产可删行只有完成逐函数闭合图后才可量化。

## 4. P1/P2：旧测试、真正退役与发布门

D10-R14：main6669 的 `with_per_family_lowering(` 字面调用点 25 文件/43 行；#999 为 26/45，
增量两个来自 [project_route_observation](../../crates/lang-codegen/src/project_route_observation.rs) 的故障/作用域拒绝对照。
以下列出 #999 全部 26 个文件的 45 处直接匹配（相对 `crates/lang-codegen/src/`；不计声明、导入、包装层间接消费者和注释）。
每条保持原始正确性合同，不把所有强制旧路由都视为仍有生产回退，也不让旧故障注入失去作用。

| 分组 / 文件与调用点数 | 迁移和保留判据 |
|---|---|
| T01 测试调度/观察 2 文件 / 3 点：`project_route_observation.rs` 2、`ssa/refine_subset_tests/scalar.rs` 1 | 真正 source-qualified 观察与故障拒绝继续存在；只有 R10 旧路径消失且替代验证保持故障能力后才移除强制开关自身，不删除观察机制 |
| T02 native / DWARF 6 / 11：`llvm/debug_local_tests.rs` 1、`native/unit_generic_container_tests.rs` 1、`native_comma_when_cleanup_tests.rs` 1、`native_nullable_when_tests/sibling_route.rs` 1、`native_resource_map_loop_tests.rs` 1、`native_return_control_tests.rs` 6 | 原源真实 native stdout/abort、DWARF 布局、所有退出/丢弃；已有现代精确对照先复用。有效 negative 不删 |
| T03 CFG / loop 5 / 7：`ssa/d10_loop_replay_tests.rs` 1、`ssa/lower_frontend_cfg_ownership_unit_comparison_tests.rs` 1、`ssa/unit_lower/control/conditional.rs` 1、`ssa/unit_lower_loop_tests.rs` 2、`ssa/unit_lower_tests.rs` 2 | actual branch/backedge/phi/fresh roots/clear/drop sequence，测试素材 fixture 已部分迁移；不得因现代 stdout 相同删除旧物理结构 oracle；fc7 nested_continue 默认结构断言 FAIL（旧 preheader 拓扑），保留原 forced 测试 |
| T04 所有权/借用 10 / 12：`ssa/lower_frontend_resource_deinit_tests.rs` 1、`ssa/lowering_entry_contract_tests/carry_join.rs` 1、`ssa/nullable_map_consume_lowering_tests/single.rs` 1、`ssa/rc_nullable_while_bounded_tests.rs` 1、`ssa/rc_nullable_while_memory_document_tests.rs` 2、`ssa/rc_nullable_while_observation_tests.rs` 2、`ssa/unit_lower_borrow_tests.rs` 1、`ssa/unit_lower_closure_tests.rs` 1、`ssa/unit_field_borrow_tests.rs` 1、`ssa/unit_field_replace_tests/temporary_copy_cleanup.rs` 1 | 逐真实来源/loan/end/owner/每代清理、同源与跨源选择、错误路径。不把前端拒绝全部替代原合法正例，诊断合同须有已有规则依据 |
| T05 Map / Text / 常量 3 / 12：`ssa/refine_tests/map_condition_tests.rs` 9、`ssa/text_extension_tests.rs` 2、`ssa/unit_constant_tests.rs` 1 | 检查原 Map/nullable/read/consume/修改控制是否仍有合法 runtime 消费者，Text/const 的退役或原诊断不被覆盖，不因强制路径拒绝而泛化 |

| ID / 优先级 | 还需实际完成 | 最后删除或保留条件 |
|---|---|---|
| D10-R14 / P1 | T01–T05 各调用点的实际原源、现代正常/故障/拒绝替代见证与旧测试消费者逐条签收 | 输出行相同不足；原错误 code/span/label、精确物理边、根和析构顺序都要对等。独立可删除的 test-only 框架小片先退，旧真实 oracle 保留 |
| D10-R15 / P1 | [frontend check_types](../../crates/lang-frontend/src/type_checking/mod.rs)、[check_ownership](../../crates/lang-frontend/src/ownership_checking/mod.rs) 及 [ssa/lower_frontend](../../crates/lang-codegen/src/ssa/mod.rs) 实际引用关系。主干和 #999 在 frontend/src+codegen/src 中字面 `check_types(` 42 文件/55 行、`check_ownership(` 21/23 行；含导入/注释/声明或新同名等可能，非实际调用计数。旧 lower_frontend 是模块名、并非同名函数 | 区分实际 Single 旧内容与 Unit 同名函数、test cfg、共享 constant/materialization/borrow helper。保留 `legacy_map_replacement_tests` 的动态槽身份，以及 container access、constant_presence、outer_borrowed_while 等实际测试消费者；全部改成同合同 Unit 测试后才删对应私有 oracle。D10-01/02/03 残余跨轮/递归 capture/环境见证专见旧证据账本 |
| D10-R16 / P2 | 不再存在合法 Compatibility/legacy body 生产消费者后，分批移除 per-family 私有分发、`migrated_family_compatibility` 及仅旧入口需要的实现/强制测试开关 | R01–R15 真实证明到达，依赖图无未迁移消费者，编译阶段边界、末端 verifier、共享设施保留。不要直接改 route 为 UnsupportedNode 代替实现 |
| D10-R17 / P2 | [SPEC-0341](../specs/active/0341-shared-lowering-core.md) 正式终态 gate 与关闭 | 精确最终树的普通/扩展/最新 V1 Spec conformance，真实 Project 同对象路线含 generated，合法 fallback/legacy/未分类0；适用双入口/双平台及真实资源释放、故意拒绝诊断、Cargo/fmt/Clippy/docs/依赖与独立架构复审。Linux FD 与 Socket 线独立，不抢做或把未验视为阻塞本合同之外能力。正式 CI 取消不能记成功，验收/证据和 Spec/roadmap/DAG 状态同批更新 |

## 5. 首个可独立核销的原样（R01）

从 `canonical_text_forwarders_reborrow_exact_incoming_loans_and_refine` 中 `let other = r#"... "#` 原始 raw literal 提取，
该原文（保留末尾换行）166 字节 SHA-256 `6af2a9fd4537b037bb78f50f407fdb2f21691aa12b9a6efe0a9cb382292ce074`，
仅用当前观察桥正常添加精确 `package app\n` 头后 178 字节 SHA-256 `f33454c72f2cc241695c77a3f85b3d7c99e9d14108264d64e033d671caec414c`；
预期 `other\n` 的 SHA-256 `7e4fa2eb8c7ac089739d5defc4489fad68a100d92082ca35c6b40a4524821f87`。
原迁移前用例实际双布局 verified SSA/LLVM 并明确观察 forward 的 Compatibility；迁移前的真实 Project 见 §6 ca048，迁移后见 §7。
main6669 与 #999 保留同原始 literal（文件其余内容有变化），未在当前未来观察12发现此例。

[shared_string_scalar_forward](../../crates/lang-codegen/src/ssa/refine/subset/shared_string_scalar_forward.rs) 的
迁移前静态有界 nomination 要求 `used[0] != used[1]`、实际两条 call loan、无直接 end；同一 `a` 的
`a,a` 形状违反该 distinct 条件。此为检查入口线索，不是已实测的第一门禁。
当时计划仅 opt-in 真实 Project 一次发射与同对象运行，使用真实源 ID 认证 `forward`、`worker`、
`main` 和实际入边，要求该已知合法旧控制的真实 Compatibility（若已迁移，明确报告新 route 而非让旧对照假通过），
精确输出与测试错来源/错 target 的拒绝。同步检查现有同源测试，禁止为推进 D10 任意放宽 loan、
直接把多个独占/不同来源混同或按 API 名称特判。实际第一门禁确认后提交最小窄修复的结果已记 §7，迁移前记录不覆盖。

**顺序边界：** R01–R09 可各自独立补证，优先已有确定合法 fallback；R14–R15 可并行做原样 oracle 源级迁移，
但真实验证仍按单宿主串行；R10–R13 不扩大语言能力，保持公共调用者；仅全部实际消费者闭合后执行 R16–R17。
当前所有 R 项均未整体核销，不设预计可删总 LOC，不因新增功能完成或有限语料归零宣布 D10 退役。

## 6. 2026-12-27：独立 R01–R04 迁移前实际证据

原固定树、完整历史验收及日志哈希见 [历史证据 §6](unit-retirement-d10-r01-r04-history.md#6-2026-12-27独立-r01r04-迁移前实际证据)（不替代当前状态）。

## 7. 2026-12-28：R01/R02 窄迁移实际验收（独立本地候选）

原固定树、完整历史验收及日志哈希见 [历史证据 §7](unit-retirement-d10-r01-r04-history.md#7-2026-12-28r01r02-窄迁移实际验收独立本地候选)（不替代当前状态）。

## 8. R03/R04 独立候选实测（本地、未交付）

原固定树、完整历史验收及日志哈希见 [历史证据 §8](unit-retirement-d10-r01-r04-history.md#8-r03r04-独立候选实测本地未交付)（不替代当前状态）。

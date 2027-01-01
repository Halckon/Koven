# D10 R01–R04 历史迁移与实际验收证据

> **性质**：固定树的真实历史验收 · **状态**：历史证据，交付状态以当前清单为准 · **读取时机**：追溯原 R01–R04 迁移前后回执和历史分母 · **唯一真源**：本页原始固定树及日志哈希；当前核销与下一动作见 [D10 剩余核销清单](unit-retirement-d10-checklist.md)

本页原样迁移自 D10 清单 §6–8；保留原节号、固定候选、历史状态、完整日志哈希和失败边界，不回填当前分母。

## 6. 2026-12-27：独立 R01–R04 迁移前实际证据

固定候选 ca048fc76d9c5603070f72210c431bf09dff22cd / tree 840a8468b9ec220f53b374348d6874a4012a266d，
基于独立 E2/E3 候选 c49c69a5，不是 official main 或新 PR。
八个 opt-in 选择器实际通过（六个 Project 同一 verified object、两个 CG 双布局物理 oracle）。
六个 Project 的 13 个实际发射函数中 **12 Compatibility、1 Refine、0 未分类/legacy**，与历史冻结分母分开。
这是旧合法回退控制的成功，**不是迁移成功**。每例真实链接执行 exit0 且 stdout 精确；
R04 stdout 不能独立证明析构，其物理 oracle 另计。

| 项目 | 实际证据（迁移前） | 单项运行日志 SHA-256 |
|---|---|---|
| R01 同根 String | main、forward、worker 均 Compatibility；5944-byte object，6-byte stdout | 6fa724b5a840c127ef57cd93f024186558100c56b40fd486f38529af65138c83 |
| R02 unrelated companion | 2 Compatibility；5648-byte object、10-byte stdout | d64e376a2bac2027f9eee86168db2e5bf3798adbfd6c0a6e3c508fa363829c0f |
| R03 unused Shared compound | 2 Compatibility；6048-byte object、3-byte stdout | 55f222dc071a6c546244df635209bbd73209f4d23dd3ca4426bd921fc5d053e3 |
| R03 unused Shared loop | 2 Compatibility；6176-byte object、3-byte stdout | 2280e892fba698aeee9b6fbcc9d9b31b90b0f2253e96832c05e0823be2c24061 |
| R04 two Entry owners | 2 Compatibility；6160-byte object、5-byte stdout | 1ecc17757439aadf06f71e6fd6d464f72d331a77b2190413a60cb0252da57d3f |
| R04 unrelated String owner | 1 Compatibility + 1 Refine；7472-byte object、11-byte stdout | 5efbff692cd8d7651c38a37cf957a910e8d812c46248305b7b21ddd641151616 |
| R04 two Entry owners CG | 两布局均实际 Compatibility，SSA/LLVM、精确两个 Entry owner drop 保留返回值 | 2c7cb60a80b5b2b507f5c6cd202030658a8d6bd77d49818e58b1077d387b2c4f |
| R04 unrelated String owner CG | 两布局均实际 Compatibility，SSA/LLVM、实际 Entry drop 在 concat 之前 | efd7b569950f1310a08f5499ef33928e6281bef1c8d938e6b38fc226909e392d |

当时下一步先迁移 R01 中 forward 的 Shared 实参转发；Guide10 已允许同根同时存在多个 shared loan，
不新建 exclusive/owner/ABI 规则。即使 forward 迁移成功，原实际 worker、main 的回退仍应独立核销。
本节保持 R02–R04 的上述真实迁移前回退证据；R01/R02 后继结果另见 §7。

## 7. 2026-12-28：R01/R02 窄迁移实际验收（独立本地候选）

本地候选在上述精确主干上复用既有独立 D10 增量（旧候选 `e46b76fc356a563dc610b54832150237cd15655e`），
不重新分配 Spec 编号、不恢复已归档的 V1/V2 Spec。原两份 embedded fixture 的修正已经 #999
主干交付，本批不重复纳入。固定实测候选为 `5ed7e832dd87747ef0102d6e7180cd4530ce09db`，
tree `bd8a4b61c51b8802448945cadd869f2edabff23c`，基线 `5fb316e3d810f155a04054ea477a67159670fd36`。
2026-12-28 SGT 10:11 起，Mac 单物理槽、双非阻塞锁、独立新 target、真实进程检查与剩余磁盘预检后，
两次真实 Cargo 测试构建成功；三个 CG 和两个 feature-gated 真实 Project 的精确选择器 **5/5、EXIT 0**。
每项从该候选 Cargo JSON 中认证 manifest/source/实际 executable，核对 `--list` 唯一名称后以
`--exact --nocapture --test-threads=1` 执行（两个 Project 另加 `--ignored`），各实际 1 次测试，无空选择器。

- R01：沿用每个实际 Shared 源位点自己的已检查 call-loan，允许两个实参共同转发同一个 incoming
  Shared loan，不引入/结束该 loan 或合并 exclusive 根。真实同一对象中 `forward` 的 source unit/item
  为 17/1、source span 54..107，实际 Refine；`worker` 与 `main` 分别来源 17/0 和 17/2，
  span 12..53 和 108..177，均真实 Compatibility。两条实际 DirectCall 入边分别证明 main→forward、
  forward→worker。实发射 5944-byte object，链接同一对象形成 34760-byte executable，原生输出
  `other\n` 恰好 6 字节，exit 0、字节精确。仅 forward 的窄源迁移通过，worker/main 是真实剩余消费者。
- R02：复用已计划 nominal owner 与每 Unit 一次 companion member 索引，分别认证静态 qualifier
  与 owned 结果 P，保持原 p28 正对照及 OTHER 的 Q companion 产生 P。真实同对象 `main` 来源
  17/5、span 81..160，`Q.origin` 来源 17/1、span 54..76，两 body 均实际 Refine；main→factory 入边来自
  source span 108..118 的真实 DirectCall。5656-byte object、34792-byte executable，原生输出
  `companion\n` 恰好 10 字节，exit 0、字节精确；0 Compatibility、0 未分类。仅核销这个窄组合。
- R03/R04：本节固定 5ed 树仍只引用 §6 历史迁移前实测；后继新树实测单列 §8，不把旧 8/8 PASS 当新迁移。
- R05–R17：保持现有核销要求；R07 的独立 V1 原样 Project donor 另批复用；无新公开 API 或默认观察开关。

原始编译 JSON、执行日志与 artifact 身份记录保留于独立本地验收缓存
`cache/evidence/d10-5ed7e832dd87-actual-20261228-101140/`（不提交原始大日志，按证据保留规则）。
编译命令为
`cargo test --locked --offline -p lang-codegen --lib --no-run --message-format=json`
和 `cargo test --locked --offline -p lang-cli --features project-route-observation-test-support --bin kovenc --no-run --message-format=json`。

| 构建证明 | 实际 Cargo JSON 日志 SHA-256 | 由该次构建选定测试程序 SHA-256 |
|---|---|---|
| lang-codegen / CG lib | `f774dc6c43e7c1952c1d194220dddfd434cb249bac275b515822029545e383c8` | `bd1eb0742fa5c926aaa5aba9fa19184411427b0f9b2adbb53aad58599c6f9920` |
| lang-cli / kovenc（仅测试 route feature） | `858de00be00a5a3d98032d35cb3decf71f7ce7da6069ebad446433715769b132` | `e603abc4775cd579bd884aeb1b8d2e92cc150df7cdc3b3cba66d35c900b6442e` |

| 精确选择器 | 有界结论 | 执行 stdout 日志 SHA-256 | 执行 stderr 日志 SHA-256 |
|---|---|---|---|
| `canonical_text_forwarders_reborrow_exact_incoming_loans_and_refine` | CG：canonical Text 双布局、实际 SSA/LLVM 与两个 incoming Shared 位置；无 direct call end。 | `8b43d32a30a0ce9af18dea490bed62cb96c7380757e81b7a4b9b6e2ee48dae23` | `e076b46a18caa7aeb1d23185ed1415890a923c7eede933ff0be403997d429e9c` |
| `companion_members_index_reuses_exact_owner_and_rejects_other_qualifier` | CG：精确 companion owner 索引、拒绝错误 qualifier。 | `ed4c5c0b86e07a381723d554915be8d07f1b42d847d31f7ecc7fc41a275ec877` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `original_p28_companion_factory_refines_exact_nominal_dispatch_and_owned_result` | CG：原 p28 / OTHER 双布局精确 nominal target、owned result 与物理证据。 | `290a28eaf88e3a7883c8e477b2a7efd0c9168a71acc8d3a6731c696e7c86dbb2` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `original_same_root_string_forward_observes_actual_refine` | Project R01：原 6 字节 stdout，实际 forward Refine，worker/main Compatibility。 | `a42c63d8401aa2ce28ce5196634ec2cb4d631c588277758aaca79d0de2482eb6` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `original_unrelated_companion_factory_observes_actual_refine` | Project R02：原 10 字节 stdout，实际 main / Q.origin 两个 Refine。 | `1ecd9cb01ec780283414097e7d70230ab921ed3eed0b8f6c9152a047a1194009` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |

两次真实 Project 的当前独立分母是 2 个原样 / 5 个实际 emitted 函数：**3 Refine、2 Compatibility、0 未分类**。
§6 旧六程序/13 函数（12 Compatibility、1 Refine）的 census 仍为历史，不能与本次交叉减计而称当前全集、
重跑六程序或全局归零。构建与上述定向 5/5 归属固定实测树，后继仅文档更新不重跑；未运行全工作区 check/Clippy、
完整语料、正式双入口/双宿主 CI，也未合入 main。保留其余实际消费者、共享设施及有效测试；不能据此删除全局
Compatibility、宣布 SPEC-0341/D10 退役或启用新语言/ABI 合同。

## 8. R03/R04 独立候选实测（本地、未交付）

后继固定树 `8de0540a95d5003aecca9ead62dba80a626fed48` 的串行定向验收 12/12 已通过；详见 [R03/R04 实际核销证据](unit-retirement-d10-r03-r04-evidence.md)。
R03 两个原样 f、R04 两个原样 f 均 Refine；四个真实 Project 实际发射 8 函数：5 Refine、3 Compatibility、0 未分类。
三份 main 的实际 Compatibility 仍待核销；历史 §7 独立树的 worker/main 仍是剩余消费者，不合并不同树的计数。
后继 [R07 九例与三 main 路由诊断](unit-retirement-d10-r07-evidence.md) 固定 `2b5f1dbc`：9/9、57 Refine/0回退/未知，三 main 实际 family gate 拒绝而 Compatibility，诊断不算迁移。
后继 [三 main 部分迁移](unit-retirement-d10-driver-evidence.md) 固定 `0da33299`：两真实 Project PASS、4 Refine；compound Project FAIL（f Refine/main Compatibility），CG 首 compound FAIL，后续未执行。三 Project 共 5 Refine/1 Compatibility/0 未分类，单独分母。后继 [R03/R05/R06/R09 实际验收](unit-retirement-d10-r03-r09-evidence.md) 固定 d361 CG12/12、69ea FE1/1+严格Project7/7+R09观察2/2；七份17R/8Compat，R09单独5R+6R。本轮不重复执行旧 5/5、12/12 或 8/8；未运行完整语料及正式双平台 CI，不宣布全局退役。

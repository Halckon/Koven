# D10 R07 九例实际 Project 与三 main 路由诊断

> **性质**：专项真实路由证据 · **状态**：本地定向验收，未交付 · **读取时机**：核销 D10-R07 或推进三份仍 Compatibility 的 main · **唯一真源**：[D10 剩余清单](unit-retirement-d10-checklist.md)、下列固定身份与原始日志哈希

## 1. 固定身份与不同分母

2026-12-28 CST 串行实际树 `2b5f1dbc3791e817558764ac931b5a1cc9f6ade2`，
tree `014cbc133f7c7e5dbe4c4b7965012f66b5ac659e`，基于当时 official main
`5fb316e3d810f155a04054ea477a67159670fd36`。该树仅在前述 R03/R04 已验树后添加九个
既有 V1 原样 Project 观察测试与一项三 main 原样实际诊断，不改变生产语言、ABI、Guide 或后端行为。

- 两次实际 Cargo 定向构建（lang-codegen lib 及 lang-cli kovenc，仅测试 project-route-observation-test-support feature），
  两份 listing 通过；9 个精确 CLI selector 每项原样真实 Project 构建、同对象、执行及原 stdout 通过。
- 九个 Project 实际发射 **57 Refine、0 Compatibility、0 未分类**，独立于历史普通/canonical/冻结13分母。
  三 main 独立诊断 selector 真实执行 1/1，**OBSERVED**，未修复其 Compatibility。
- 保留前述 R01/R02 固定5ed树 5/5、R03/R04固定8de树 12/12、原 ca048 迁移前 8/8 各自证据，不重跑、不跨树相加。
- 其余三份 SPEC-1382 handle donor 9bbfe2075、#997 补充 Project 及其他 D10 项仍按清单核销。

## 2. 九个实际 Project 的独立原样结果

每项使用既有原 V1 fixture 的精确原源，并加已有 `package app\n` 项目首部。
观察器对真实 verified object、发布/链接和实际执行身份、源码登记、源 anchor 与实际发射记录进行核对。
下列每项 exit 0、stdout 字节精确；所有发射函数（包含实际 generated 如有）均真实 Refine。
不能据此将其它合法闭包、循环或 ABI 组合推断为已迁移。

| 原 selector | 原源 B | 实际 object/executable B | stdout B | 实际发射 Refine |
|---|---:|---|---:|---:|
| `cursor_cfg` | 1630 | 24824/35880 | 289 | 8 |
| `returned_closure_scope` | 618 | 22488/35288 | 90 | 5 |
| `stored_result_callback` | 449 | 12912/35480 | 39 | 5 |
| `element_field_replacement` | 1424 | 43008/52792 | 62 | 7 |
| `sequential_when_early_return` | 791 | 29376/35928 | 49 | 10 |
| `closure_selected_factory_arms` | 363 | 11032/35288 | 32 | 5 |
| `closure_known_selection_beside_factory` | 695 | 16664/36040 | 29 | 9 |
| `closure_captures_result_with_inner_closure` | 398 | 11808/35704 | 13 | 6 |
| `closure_phantom_parameter_receiver_control` | 392 | 10176/36440 | 6 | 2 |

原源、Project 与准确输出经 27 次 SHA-256 核对；实际清单记录相同哈希：

| 原 selector | 原源码 SHA-256 | 包装 Project SHA-256 | 预期输出 SHA-256 |
|---|---|---|---|
| `cursor_cfg` | `2529e64f222b5f16f8338362e22874bd4d85099e782e70b22c5ea60d1cd30efa` | `aa3823b693c7d2f3fb8d2ab2e4783ff23050434eff82f0f817105312264c9b21` | `0aae231750bb08190ef90bbe21ac56e82471fa461ee3410f4ec2590359db94b6` |
| `returned_closure_scope` | `1c5be24f7e276e386015603908c928f3babe2110258d4a8fc1848ef55a2cf49d` | `e7502d1876be8fd0ac48a1d2284bb7ead18e9d8a5ac41eb9132ce643df6060ec` | `25be047abfb150dce049f7d0008effc78068d3c8a9e6f7d95cd8f8e7995afc98` |
| `stored_result_callback` | `6e16a42a42dae2a2a9aba70e479a9a16bee4f2923a77df1007f0f7056df49b85` | `74e002121e9e8e09c44e1ed14bbf68a561ff550c5c9902375b747a7d37951fb2` | `63413e9519b96799ef8eefbd959238c57b4349062ac171fd04f3fc2eaef98452` |
| `element_field_replacement` | `07a29c60b6a5b63e8359331ff0f8adcb70c36555e4d4599d297fc36866b4c2a3` | `55fc6f73c2b55075ceb74505507c9231a373551ad8b0f966658a542af0f3ebe8` | `8b87e1d5baf94c59c914a716e855ede0fa7567a97506ed4a573d86ce191e38b0` |
| `sequential_when_early_return` | `2d39b6b116ba7c080aa80a0d55fe89bd4d3217fd62812d9912e02274b0e19259` | `671236412f82ec8c48610de8a67deddbf41efeaa48ed31348b74191a46f9bdfc` | `589c5f468eec5fa44ac0a69f7be3b577ac8807c3d857b703040fa90b913d6412` |
| `closure_selected_factory_arms` | `d560a94a9b4f3d761fa87e1d3e9fd5d14b72126edd78d0780f9084f416afc4e7` | `6b0ae04614cedeae1f20730d439c24ebfb5df676e96310b2f440b0c37fed24dd` | `66b098be8a1aa86dcd247d673b00bef802907db346bfede00d020e00c2ac56e5` |
| `closure_known_selection_beside_factory` | `da93d090642a44d875be29df8bfb991f22f03050ef55dddb8ffea4b8ce1d85a1` | `3923a9c85e77c827d303bb1a6d3df650e4aefa0391f490d5576eedc94fa26d06` | `cff4a27ad1bfb0b79c207143f7c9e46cb2a83adc2b47e3b0cf21c06304a9ffc9` |
| `closure_captures_result_with_inner_closure` | `5483acde2207709170db5e6cc448b072dc04cac3cacee3c935104b892216d125` | `0dd50d4d5b92b7b35130bd0bcae2ababbf51486aceb88cd323122ccdb9389246` | `7ab68478b9e50c35b4cf98457a201dbef209e54d42d383da0e2d3fa7405902ca` |
| `closure_phantom_parameter_receiver_control` | `cce1f5712fa67055ea540c83e7680771db6e169564b8fd24132bf0f904a2fecf` | `e5fcfb1588d6106fefbca6102383217137d8dfb454112c1687d17a964f2cb7e8` | `2ed27c1421e6928dbe13dbfdb5c59e1045b30341fe7ebe05700006bc5ac572c0` |

## 3. R03/R04 三 main 实际第一门禁（仅定位）

承接 [R03/R04 已验记录](unit-retirement-d10-r03-r04-evidence.md) 三份实际 main，
原样使用同一 canonical source graph，实际合法 FE、完整 verified SSA/LLVM 通过，真实 DirectCall 入边与 f 及实际源 span 匹配。
三个 main 的真实 trace 均为 entry=true，signature=true、body=true、accepted=false；
loop、temporary、drops 均 true，family=false；boundary 为 subset-and-fallback-rejected，最终均 Compatibility。

| 真实 main | 位置（source 0） | 实际 Call 源位置 | 实际 physical ABI |
|---|---|---|---|
| unused-shared-compound | 89..166 | 112..121、130..140 | 每次两实际 Loan 实参，返回 fresh scalar Value |
| unused-shared-loop | 120..196 | 143..152、161..170 | 每次两实际 Loan 实参，返回 fresh scalar Value |
| two-entry-owner-return | 89..165 | 121..146 | 实际三个独立 Value 实参，返回 fresh owning Value |

三份均未迁移；不能从原 f 已 Refine 或该诊断 selector 成功推断 caller Refine。后续仅在已批准窄语义下核对 family 边界；
不新增清理假事实或放宽其它 family。未重复执行前述同对象 native，也不将这三个诊断函数并入九份 Project 的 57 分母。

## 4. 可复核编译、列表与执行证据

原始编译 JSON、identity.json、results.json、listing 与逐个实际执行日志保留于
`cache/evidence/d10-2b5f1dbc3791-actual-20261228-110502/`，不提交大日志。
实际 14 记录（两个构建、两个 listing、9 个 Project、一个诊断）之 stdout/stderr 28 SHA 全部复核。
两个实际 Cargo 编译 artifact 的二进制 SHA 与 manifest/source 均属固定2b5f工作树；
十个精确 selector 均在实际 listing 中存在且执行退出成功，每项实际一测试通过。

| 实际编译 artifact | Cargo JSON SHA-256 | 选定测试程序 SHA-256 |
|---|---|---|
| lang-codegen / lib | `9c23dbf329a56be0de49797158e30610ccff67fc3d95f6a3bfba597c19fae3de` | `f9ddd99685841a21943203b5a26394ee39197af48034853bd694e3f1a2dbf5f7` |
| lang-cli / kovenc | `9a27e3255ea04719062533166a64da6f0ba97a575597b4c4da0f81081065a1d2` | `899430e4c19bd0669e2ccd7550c41c1e4ef8e854f9f128d43926dd443986f709` |

| 实际 selector | 执行 stdout 日志 SHA-256 |
|---|---|
| `cursor_cfg` | `1661215895fc8befb4ff81cf01a7da69243816ce72acfcd307af6ec82fea1f2f` |
| `returned_closure_scope` | `12e822d65ed453b25e9ef42e489c4b8c4579ab2133546b2111aecd2c0e5541c7` |
| `stored_result_callback` | `158bf5a17f2da3bc3ab98a627d96d6a96213ab08eabf8e204be77509f7f659cd` |
| `element_field_replacement` | `ed36340764f0bf850d7bde5e19df49b94abd98b4d2180548fe57c4da2c93e3a3` |
| `sequential_when_early_return` | `e4d98c00935d33ae96006e747fde9a5157203b315be63ac9a8d2595271ccfd5f` |
| `closure_selected_factory_arms` | `1517be170b793adfb9e3063a344007e1221c2c4a0fc4a6c6d6db871e9128103c` |
| `closure_known_selection_beside_factory` | `1e55baea2bb8982d0c866de55afc3f45811764f6458cbf144a282ba9eb16923c` |
| `closure_captures_result_with_inner_closure` | `9edda82244fbf96e7c8a769bf7c15c959c9a1e020bb1b1196f60968227fca6f0` |
| `closure_phantom_parameter_receiver_control` | `6adc7345c57a25f9beffc9f1c58035f9a0ec782cc7a03c26711f875c64d7f9e0` |
| `original_three_d10_drivers_report_actual_route_and_ownership_receipts` (OBSERVED) | `69ad06b4b0a2f196d5628caec1db07757670439e884d5879c304d6b9ff92b407` |

上述实际测试 stderr 均为空，SHA-256 `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855`。
未运行全量语料、全工作区 check/Clippy、正式双入口/双平台 CI；未推送、未合入。
本记录仅为已测固定源码的文档后继，不能授权删除 Compatibility 或关闭 SPEC-0341。

## 5. 2027-01-01 历史选择器补对账

本节保留 §1–4 的原九例分母与当时未观察结论。只读补核本地 `b64e1a393` 当前
[`v1_batch27.rs`](../../crates/lang-cli/src/frozen_project_routes/v1_batch27.rs) 的 14 个原样；未重跑测试、未改生产。
另三 SPEC-1382 和后加两例已有独立历史回执，不再按未执行派工。

- `f8218f103a78618deb6fe548c5043e22aa4519e1`（tree `8181c7cf11b7abf602f8d386c5e12f09092796f7`），
  `e23-f8218f103a78-actual-20261228-175803`，identity SHA-256 `55618d7c1f481732f35fc79751bc9d877b82acf9214ebf4765d81bbd983236a3`，
  results `4a1461b11f3c5aab7a89f8c5fadeb8ad0fac6dc5336620fa738980cf67362f0a`。
  三 selector 均 PASS，19R/0C/0 legacy/0U；同一批其他不同合同的失败仍保留，不称整批通过。
- `9ca76e6f3a8dda4d20c4edbc2ef91185ac003b25`（tree `c963152c73a3e23f25377223f3fdc9e3426c1e69`），
  `e23-9ca76e6f3a8d-actual-20261228-195503`，identity SHA-256 `2684a2b5cba04d56a050e6d04f76869478cd03603347b146fc69206c9102f9c5`，
  results `ae33a5c8bc17275cd3f5b87f760004a3d61731b574ff3f5db3a30c7f804ea6e4`。
  两 selector 原账为 OBSERVED（rc0），9R/0C/0 legacy/0U，不改作严格门 PASS。

两批均实际同对象、发布/链接并执行 exit0、stdout 字节精确，五个 stdout 日志和空 stderr SHA 与各自 results 重算一致：

| 原 selector（`frozen_project_routes::v1_batch27`） | 原源 B | object/executable B | stdout B | 实际 R | 日志 SHA-256 |
|---|---:|---:|---:|---:|---|
| `handles_box_success_and_error_propagation` | 1102 | 24576/36088 | 88 | 7 | `5d0040ebf2de7425a7abfff2d1a4f493b84bd220bc3fb102169264d4788bf970` |
| `handles_error_rc_shared_and_sole_retirement` | 781 | 22792/35784 | 47 | 5 | `b6549ea2ece496f0f4cb6500546f091c248758731dcee2223645560c3bd376c2` |
| `handles_box_borrow_through_nested_owners` | 1052 | 33536/36184 | 43 | 7 | `df3ac70c92eeac5bfa9c5697c4c393617abc88dd6d5e070ac875c6ac6ac8d3d6` |
| `closure_unused_returned_owner_stays_lexical` | 299 | 10536/35192 | 22 | 4 | `39ebf53f3605636f8d138cf120cbf8f27a2622cd662525d326a92eb4ed321b26` |
| `stored_result_three_owned_captures_with_repeated_arguments` | 620 | 24368/35704 | 56 | 5 | `d63cf109f4165c012a554c74b027dc4fa13593de12345c499604c6fef41deed9` |

五个原 raw（含既有 RESOURCE 前缀）经当前固定 b64 重新提取，SHA 均与既有观察器及实际日志一致：

| 原 selector 类别 | 原 raw SHA-256 |
|---|---|
| Box success/error | `d3bf45f3f8bef57ddd13ebee4ddf10e5cbcc5bb8b74ba6f72511a5b378938558` |
| Rc error | `5aacaf43492bbcba4ea74f6709d3ae76aefa61533949f03fa4bcef0cedd33598` |
| Box nested borrow | `cbb808689b1c2f2c420744c352f7d0afaabc54642a81560422ed5597b51c4a25` |
| Unused returned closure | `19d0604327702273b5e4e74da4534fdc264b58558d51d2583e6e111bee51a724` |
| Stored Result repeated arguments | `4af647f977a0dda4264e4ebde3ba15b4eba78e669fb2ed197791a29bfaaee9ae` |

现有 14/14 原样各有历史同对象实测，三组分别为 2b5f 九例57R、f821 三例19R、9ca 两例9R；
不将跨树发射数相加为当前分母，也不声称在 b64/main 重跑或全量通过。当前八种 `ProjectSourceRole` 至少各有一个实际历史实例：
2b5f 九例普通41、Deinit8、PlannedThunk8；69ea 两独立专项（`d10-69ea81d5bfcc-actual-20261228-120646`）
实际 `OwnedNested` 1、`ScopedWorker` 1；ce22 的独立 [SPEC-1109 initializer](../../crates/lang-cli/src/frozen_project_routes/generated_initializer.rs)
实测 8R，其中 `DirectBorrowedWorker`、`DirectBorrowedInitializer`、`DirectBorrowedThunk` 各 1（日志 SHA-256
`ed9381a51c473190402458cbb7c328c5b2f53b491933a211c837421cb46b7e16`）。代表角色覆盖不等于所有实际发射调用边或全语言覆盖。
R09 历史提前返回边界及后继实际补账见下节及 [D10 当前清单](unit-retirement-d10-checklist.md)。

## 6. R09 · 专用发射完成事件边界（只读定位，尚待实际观察）

固定本地 `b64e1a3930fa83fc989cbcfe6a26edceca0f7bc9`（tree `ef7776bb7d16d22f116e1f31405ac4cb963d61d7`，official 基准 `b6ee3f146b6c0ccfdcf8b3ae2c9978d37271a358`）。
[Project 观察器](../../crates/lang-codegen/src/project_route_observation.rs) 只从同一 verified Program 的实际发射完成事件、source/instance 与入边分类，没有事件即未分类；
[planned_body.rs](../../crates/lang-codegen/src/ssa/unit_lower/planned_body.rs) 62 行登记计划，但下列五条实际专用发射边提前返回，绕过普通完成登记（761 行）及旧路径登记（973 行）：

| 真实生产边（b64 固定行） | 发射者 | 尚待证明 |
|---|---|---|
| 112–114 | `closure::local_nullable::lower` → `refine::build::nullable_recurrence::emit` | named ordinary `run` 与实际 thunk 的同对象完成身份 |
| 129–134 | `closure::nested_planned::lower` | named owner 与实际三个 thunk（`emit_preallocated_nested_body`） |
| 135–142 | `closure::rotating_outer::checked_shared::conditional_break::lower` | checked break 的实际完成与入边 |
| 143–151 | `closure::rotating_outer::checked_shared::lower` | selected rotating 的实际完成与入边 |
| 152–169 | `closure::rotating_outer::checked_shared::direct::lower` | direct shared 的实际完成与入边 |

这是历史源级观察缺口定位，不证明每个形态已实际落入未知或 Compatibility。当时最小待观察原件为
[ordinary owned nullable recurrence](../../crates/lang-codegen/src/ssa/unit_lower/orchestrate/local_nullable_intake.rs) 的 `SOURCE`（原 raw 600B，SHA-256
`9fc850bbedeca10ed2b0ad6657e9e52e4a5578fa260f5c6cf6c6f543063fc671`；`package app\n` 后 612B，SHA-256 `3fcefc6b654d18aff20910c65ace2688e85e8927f8ebe3150b1478b4252459be`）。
其既有严格测试验证双 layout 与 SSA/LLVM/物理清理；Mac native hook 的第四行是 hook 自身输出，普通 Project 预期仅前三行 `zero returned\nread-old\ntwo returned\n`（36B，SHA-256 `27bef6d2368e82302a372a846a6bb77dd4b2859cc126913ec3db1b6073668684`），当时未在公开 Project 实测。
当时应先用现有同对象观察桥记录整个已完成发射分母、实际 `run`/reader/entry/thunk 身份及入边；不预填 Refine、不更改生产准入、不重复既有负控或已证八种角色。

2027-01-02 后继实际同对象验收：`6ea5dc20` / `e23-main057d-37fa0dd-resume-20270102-044423` 真实5 emitted，3R/2U；`run` FID(0,1) span80..440、Unit6 item6 token1 Decl75 ordinary，有 main 两实际 DirectCall，缺完成事件；dead seed `move {}` FID(0,3) span140..147 Expr10 PlannedThunk，同 owner、无入边，仍 U。`e26de885` / `e23-next-seven-e26de8-actual-20270102-051556` 仅在 sealed local nullable emit 成功后登记实际完成，不改变生产路由，真实同对象 4R/1U：run 现 R，read/main/live thunk R；dead seed 仍 U、零入边且包含在总数5，保持原分类规则。两次均原有输出36B exact/exit0；后继实际日志 SHA-256 `4c929a8d97228bcf53efed0a1e5fbd52b8f78dfc53346df153d69206f6132bb9`。仅此一 named emitter 观察补齐；其他四边及无入边 emitted 的合法核销方案未完成，不能删分母或全局关闭退役。

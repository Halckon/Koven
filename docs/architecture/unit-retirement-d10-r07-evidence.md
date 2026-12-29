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

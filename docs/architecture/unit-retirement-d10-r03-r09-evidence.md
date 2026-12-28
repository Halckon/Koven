# D10 R03/R05/R06 与 R09 后继定向实测

> **性质**：固定候选的真实定向验收 · **状态**：本地实测，未交付 · **读取时机**：核对 R03/R05/R06/R09 后继实际验收 · **唯一真源**：[D10 剩余清单](unit-retirement-d10-checklist.md) 与本文对应的实际日志

## 1. 两份精确树与结果

- 2026-12-28 CST 候选 `d361fdcfc806bf064b8f261fc9f35b171c526116`，tree
  `3b64cb6e78a41577dc2f30682579791faecd6ad8`：12/12 CG 正/负定向 selector 实际 PASS；
  R03 两布局三调用方物理验收全绿，R05 四邻控实际目标 f、R06 两原样的各布局及负控通过。
  FE 单项因 generic 测试语法（L0018）失败；CLI 测试模块路径 E0583，未执行 CLI。
- 后继 `69ea81d5bfccac61a4808f5934ec85cee5b22afc`，tree
  `c46d00df5c80884a035153096cac5df615812509`：仅针对以上 FE 测试语法、CLI 测试路径，
  新增 R09 OwnedNested test-only 观察；生产 crates 与前一树 CG 源完全相同。
  FE 1/1（合法 generic 拒绝凭据对照）、严格 Project 7/7 PASS、R09 原样观察 2/2 OBSERVED，
  合计10个执行 selector 完成，均 exit0，未重复 CG12。两树 base 均为 official main
  `5fb316e3d810f155a04054ea477a67159670fd36`。
- 旧 `0da33299` 的2 PASS/2 FAIL 证据保留；本次 compound 后继 f/main 均 Refine，
  遗留 CG subcases 已由 d361 完成。此前 loop/Node 同对象 Project 通过没有重复运行。
  之前 R01/R02 5/5、R03/R04 f 12/12、R07 9/9、R05/R06 诊断2/2 分母均为各自固定树。

## 2. 九个实际 Project 与实际剩余路由

七份严格 Project 实际 **17 Refine、8 Compatibility、0 未分类**，四份 R05 目标 f 已迁移但
其余八个普通调用方/被调用方实际仍回退。两个 R09 实际观察为 ScopedWorker 5R 与 OwnedNested 6R，
各有独立真实源码/入边身份，皆0 Compatibility/未知。下表对象/可执行大小与物理发射记录来自
同一真实 verified object；各次原生执行 exit0、stdout 精确，未用 stdout 推定路由。
普通函数行按实际源码名称/span，R09角色单列，不按名字猜测生成路径。

| 项目 | 实际 Refine / Compatibility / 未分类 | 实际普通回退源 span（SourceId0） | 对象/可执行/输出 B | 对象 file id（device 16777230） |
|---|---|---|---|---|
| R03 compound | 2/0/0 | 无 | 6024/34648/3 | 1261273302 |
| R05-A | 2/2/0 | inspect 35..99, main 214..311 | 7728/35016/18 | 1261273327 |
| R05-B2 | 1/2/0 | sink 52..181, main 263..337 | 8600/35000/24 | 1261273357 |
| R05-B3 | 1/2/0 | sink 72..261, main 365..456 | 9960/35096/31 | 1261273382 |
| R05-C | 2/2/0 | inspect 35..99, main 192..258 | 7048/35000/16 | 1261273407 |
| R06 projection | 4/0/0 | 无 | 8584/35656/5 | 1261273432 |
| R06 factory | 5/0/0 | 无 | 9912/35096/29 | 1261273459 |
| R09 scoped | 5/0/0 | 无 | 12144/35384/17 | 1261273484 |
| R09 nested | 6/0/0 | 无 | 8000/35432/0 | 1261273510 |

R09 scoped：source unit17/source0 的 `run` 12..162，实际 (0,0)、role=ScopedWorker；
`choose` 163..552 (0,1)、`main` 553..684 (0,2)，两 PlannedThunk 306..329、478..518，
真实独立的两 run 与两 choose 入边及反例均通过。R09 nested：run 12..182 实际 (0,0)、
role=OwnedNested；main 183..277 (0,1)，四 PlannedThunk 65..72、98..105、137..149、156..163；
源为原170B prior-thin body 加派生零轮/两轮 driver，保留原物理 oracle，不把空 stdout 当析构证据。

## 3. 精确源码与预期 stdout

下表原样/Project 包装源码及预期 stdout 的 SHA-256 均独立按固定源码提取或派生并验证长度；
真实构建按实际 Project 源登记、同一 object 字节与已发布 executable 身份检查，
实际输出逐字节比较。实际临时对象已由 fixture 正常清理，日志仅保留物理 identity、大小及
字节等价通过；原对象 binary SHA-256 未生成/无法恢复，不伪造。测试 binary SHA 与原始执行
日志 SHA 可复核。源码的派生 driver 与原探针明确区分。

| 项目 | 原始/派生源码 B；SHA-256 | Project 源 SHA-256 | 预期/实际 stdout SHA-256 |
|---|---|---|---|
| R03 compound | 154；`4447afcea612a6fd062280308ff86ce391ac643a8e6461f330a783a85196a93b` | `c84ccace55980cb419aa86aa48d0cee43f2810fc06d83a299e572ee92f0d9b7a` | `dc51b8c96c2d745df3bd5590d990230a482fd247123599548e0632fdbf97fc22` |
| R05-A | 299；`bfec10fa9f0b7faf462b32bd0b008c590cd17855ce35f4efc73aa2be2462a5a1` | `7dce317a0811d1d86ac4274d70425065dc6ad907f40872b7410c070941ffb7fc` | `a152222c6fdf0b938a1a8e27194f87a7f5edf21075826151379848885b9dea13` |
| R05-B2 | 325；`1a79886a4324258de0b82d44ed0f4733c5361a0825031fdfc8fdeeaea3efa8a6` | `b347ae2656bbffe79528a3c5c1be9f4ece5ceaa79804c30ccd4d98aa5d285ef2` | `51a53dc651032cf133a189122e65cb7bc88cabdaa70a4309567ab130016328da` |
| R05-B3 | 444；`357a2c54c8bbb09973f81ff76a6f101b88775fb053c34e23faba58ce65f54381` | `7d61a730860be7892b4e80d8885ae705a52d046b3a2802d3077cb1af667f8c0d` | `39898b897111c9bd3bbbd7f8f7df555d8a767e7340dd8e102240b4050c73fa9a` |
| R05-C | 246；`ea484524cc5913790c52f126e3dda4d392b6d7aa004d079d1141fa25205ff34c` | `56016b39d01e76e9ea702db150ebf187fc2b378a0f97b8cd16351ee57c03d869` | `3700b45719fdd4d7781a8291bfceffe114fda7f711014e66244c1620def96ca6` |
| R06 projection | 352；`7ff64bd39b83c4b6d1f4a9db7df17513a18c5bfd5701a4babcc1c8b9e3e75ebd` | `3898b9c703c5aedb31cc09293bb44eb12a10b390eb66ccafcf74e06dd8737e6d` | `a6328afc76e9db71da297ebff4b0d3e7a7eb3b01d917c05a6573fef121b6ecb6` |
| R06 factory | 435；`9124337af45f36db36038dc0007af8883922e06b05d545aaddd93ded67690147` | `924c1eb2f9fab683e55b18a2490e3c78fc68078655595ab4bb623a30ab21cbe2` | `4770775113e1318c7b1b26337bf58cc06335997589b614403e7a68bc527e2c7f` |
| R09 scoped | 672；`09607899a64359d7e569a04de1133240535f8cbff590843c4c1702d28cd31945` | `9d3a31412ec4ef58c6a3e52e7dbc44662f3a771fbec28be63e83816801e5bd77` | `f1f7707039593a98d0497024fe0d7c039f01470def63fa8f167679e099c727f3` |
| R09 nested | 265；`77995c23d5f907ba07f0769adb8d142c8d968c7b0177d83c99d6cf26b442316f` | `1775b0b4ba03ce2f1f25a29364284dabc6486bbea64cc88c43a9b99c817b2b31` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |

## 4. 实际执行日志身份

原始 evidence 目录分别为 `cache/evidence/d10-d361fdcfc806-actual-20261228-120046/`
与 `cache/evidence/d10-69ea81d5bfcc-actual-20261228-120646/`，实际32记录共64项 stdout/stderr
SHA-256 与四个实际选定 test binary 文件内容均逐项复核。以下固定保存各记录身份，编译/listing
不是另加的 selector PASS；OBSERVED 是真实路由观察而不是预设迁移验收。

### `d10-d361fdcfc806-actual-20261228-120046`

- lang_frontend test binary：`7ec038c018d78c52ceee3678934020f8f905e4c24e0b26ad76f209ff330b5cd4`。
- lang_codegen test binary：`a00d2c4b60059789f34e0b83de20d54497e687294cda85c7cbae0261c39e0f72`。

| 精确记录 | 状态 | stdout SHA-256 | stderr SHA-256 |
|---|---|---|---|
| `00-fe-compile` | PASS | `f607a30ad71186a710a496c5fdf9770611dd69fda11531138df6ae838f631b4b` | `4bbb62bbe25e72e832d976643dc193949c0897c6efd06bd8a1b17e931fd31f45` |
| `list-frontend` | PASS | `0f6b873f4643ef1a6f9e01a4490d77c067b2202c2da905808378fd03e06a83fc` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `signed_driver_normal_loan_end_is_exact_and_bounded` | FAIL | `ee22a8099ab59d639be07c7d176fe42df93976953744d8df8ca6d2d959e69009` | `13c55c8267ecd41b17c944737e88f2f8fd1ace9b3298513d715a0758c89671e9` |
| `01-cg-compile` | PASS | `dcb2eb5abaf9d2920826195202e79be559bd91a5856c044fe8131029b9b581a9` | `a617f187f2d8ceebb6145f9d6d5939f1f2d571fb326fad21c3895ae1469b4541` |
| `list-codegen` | PASS | `35435e7c4a60cdfb67044d1da26d5ca0ddf8e984715194fbcd9823e1ab01db21` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `original_three_d10_drivers_report_actual_route_and_ownership_receipts` | PASS | `d531351300159ed84f6ac8122249959cf262166f5c60bcc11db88210f64fb707` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `original_borrow_output_own_return_refines_exact_owner_and_return` | PASS | `93032d91bfcda6283074f8b499c037629517fc97e3f8ad86d0f5d27d92f10107` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `original_named_owner_prefixes_refine_exact_lexical_and_formal_delivery` | PASS | `930764b7a31b54d6a69ca696deefb3d7f6dd65edec050959e010b582c0f300ba` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `original_repeated_short_borrow_refines_exact_two_loan_ends_then_move` | PASS | `0f3af4f4a4ac605976b0015a4c328afd1edcd31ba3111dc0d0897af471677f75` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `original_projection_and_nested_factory_report_actual_route_and_receipts` | PASS | `0a5196b90f4e2af44e03babda9142ebd5c1af827f85c1f460d04d5112a185954` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `r05_a_does_not_admit_other_effect_or_return_source` | PASS | `9366287b0b98556bcb4a98af23002a866b6107645af34c1df3cb79a75fba0eda` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `actual_literal_output_drop_rejects_wrong_identity_point_origin_and_conditional` | PASS | `68f6792c72dbf4a3e2afe269214f7d45ebac0cf1f8e5620e488e6ca4233eb5ea` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `actual_r05_named_prefix_projection_rejects_wrong_roots_formals_and_adjacent_shapes` | PASS | `019efde300642a21b6e6e51cc86ecb590788f8b3a056ffe8b6c4fbfe8c2e5ab0` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `actual_r05_repeated_borrow_rejects_duplicate_calls_distinct_targets_and_extra_statements` | PASS | `b18b8775422c672c68e249d52d36d3d42f256b99be6480d1613ab51150a8ebfa` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `r06_typed_index_retains_exact_actual_rows_and_refuses_duplicates` | PASS | `70324863656bb23802669049dd267789a6e6b4d4f42ea77b93179f805c5d5921` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `array_for_nullable_text_projection_retires_children_before_dropping_the_root` | PASS | `4344a3fefb3b293d9af854122a0d0fe22bfb220e561432cb24fd91444977fc9c` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `factory_array_scalar_value_argument_preserves_only_its_real_shared_loan` | PASS | `c0f0aa0d8df3583eb405befa609aeaef66a78f837239b9b46c7435c7fb2fc9a0` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `02-cli-compile` | FAIL | `28f5bb56ffa81984801058f64151af352ccfe081b7afb339953eb57dc81d1e4e` | `6b6a76bb893cc35a1be98035329a215adf162c071f5ec64a7e71879f764eacc6` |

### `d10-69ea81d5bfcc-actual-20261228-120646`

- lang_frontend test binary：`507e14fb947d9ff50fc42e6eb434f6b87a0bb203f10efd988d3e56f706c9ff39`。
- kovenc test binary：`1e0f29da637218cc739b50e79fe3782796ffd79668acb24794c7be81bb2f3828`。

| 精确记录 | 状态 | stdout SHA-256 | stderr SHA-256 |
|---|---|---|---|
| `00-fe-compile` | PASS | `786bfa8927b62d94a4e7a2902654f6a2ac7c5cd6f29407e43bd9c215e9723ba7` | `9b7cfc9b46ddf93f42f0b209e0a60f23c78ebcbf0685aa5dd100262e0e08de2b` |
| `list-frontend` | PASS | `0f6b873f4643ef1a6f9e01a4490d77c067b2202c2da905808378fd03e06a83fc` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `signed_driver_normal_loan_end_is_exact_and_bounded` | PASS | `158ad14a68a7a83b7c6653019ccc449d0a4861e4674a6d23d6c18fe793923c19` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `02-cli-compile` | PASS | `948a149a30cd74c21c206fa0551ca7d9dbbd1d549adfc307599eac41e6b4a552` | `05bbb7f18e3f8f026e57638a41376cd0a6c7432925a874b58fcb961a4d96bc13` |
| `list-kovenc` | PASS | `cce85e35c6a39e378f28252cc1689fd4444ecfac7185a1b370e13a9da1d3a61a` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `original_unused_shared_compound_observes_actual_refine` | PASS | `f82139ad4ace852f4bb25b2ce4522a74322a452976c03fef65e46072e890fdfc` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `original_borrow_output_own_return_observes_actual_refine` | PASS | `3517a739ad228d54f9a6d160a301377c1b62ba4e8c114d43f8d4659ad93a8821` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `original_two_named_owner_prefix_observes_actual_refine` | PASS | `be84dd762dbc1a4ba6e0c782ccf40a9cc7c138848a327756cc959feabe18e9ba` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `original_three_named_owner_prefix_observes_actual_refine` | PASS | `4cca41e84845461d5ee57abd3290b31bbcfe68f899b79f53f559d0ea436c3485` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `original_repeated_short_borrow_observes_actual_refine` | PASS | `bf10c5140cd40b9479533ec7df5cec0575770d98997ea9702816883d85f949b5` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `original_inert_prefix_projection_project` | PASS | `e256fe9d6809c8ba740e9d58abef96a252f5260414acdd745db88eaed0119c43` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `original_one_hop_factory_project` | PASS | `680dfebfe7cbf46adb27dd5e09d38268e3e666b6df22c727209162b50aa5bd99` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `frozen_project_routes::generated_initializer::scoped_worker::original_invariant_opaque_action_observes_actual_scoped_worker` | OBSERVED | `d254c243968fbb086667f7e0353a54894b5e9c20591631a57a98ab4e73c88709` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `frozen_project_routes::generated_initializer::owned_nested::original_prior_thin_owner_carrier_observes_actual_owned_nested` | OBSERVED | `beffd23359b5bde860593a34f388b42cad2ad15780e6468a9b217761b9bafbbe` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |

保留尚未迁移的八个 R05 实际调用方/被调用方、R01 worker/main 及其他全局消费者；未运行全量语料或正式双入口/双平台 CI，不能宣告 D10/SPEC-0341 退役。

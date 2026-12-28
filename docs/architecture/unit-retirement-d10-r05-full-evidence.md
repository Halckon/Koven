# D10 R05 全源剩余路由实际诊断及 R14 保留边界

> **性质**：固定树的真实定向诊断 · **状态**：OBSERVED 1/1、旧测试迁移 FAIL，未交付 · **读取时机**：R05 剩余消费者补齐及 R14 旧结构测试迁移 · **唯一真源**：[D10 剩余清单](unit-retirement-d10-checklist.md) 与固定实测日志

2026-12-28 CST 固定实测 `fc7c3d8969b3e2de9e5f4cec66d1a8b97b753292`，tree
`ae0cf190a4b0b8ec237ce4720d5337137452d4de`，父 `b9618bcd04a12d527f26098a2cb617037ec249ed`
是相同 R05 诊断测试的独立候选，仅另带未通过的 R14 测试迁移。实际 CG 构建/listing 均通过，
两项执行一观察通过、一结构失败。此账本的后继父为 b9618 而非 fc7；**保留原有强制
nested_continue 结构测试**，未将 R14 未通过的迁移合入后继候选，不修改任何原断言。

## 1. 实际 R05 首拒

四个 69ea 已验证 Project 精确包装源，分别 rooted/memory 两布局，共8次正常 Unit lowering；
每次实际整程序 SSA 与 LLVM 验证通过，诊断观察 16 个 source-qualified actor 完成路由，
不是新一轮 native。实际全部 Compatibility，entry/signature/body/loop/temporary/drops=true，
family=false（真实访问）、boundary=subset-and-fallback-rejected。没有强制旧路径或重复调用 gate。
之前 69ea Project/实际 f 迁移与 R09 的真实分母不累加。

| 原样 | Project SHA-256 | 实际 residual scope（SourceId0，两布局） |
|---|---|---|
| r05-a | `7dce317a0811d1d86ac4274d70425065dc6ad907f40872b7410c070941ffb7fc` | inspect 35..99；main 214..311 |
| r05-b2 | `b347ae2656bbffe79528a3c5c1be9f4ece5ceaa79804c30ccd4d98aa5d285ef2` | sink 52..181；main 263..337 |
| r05-b3 | `7d61a730860be7892b4e80d8885ae705a52d046b3a2802d3077cb1af667f8c0d` | sink 72..261；main 365..456 |
| r05-c | `56016b39d01e76e9ea702db150ebf187fc2b378a0f97b8cd16351ee57c03d869` | inspect 35..99；main 192..258 |

Inspect A/C 原样相同但不同实际程序：Borrow 形参为真实 Shared Node，字段投影表达式 e1
receiver e0 解析回形参 S6、名义字段 S5 Int，实际条件 e3 `n.n == 7` outcomes=(true,true)，
外部 println e6 的实际独立临时 e5 Shared loan，sole CallReturn Drop（origin88..94），无 direct
end/其它 formation。实际旧物理 incoming Shared loan → HeapFieldRead → Compare；
true 分支 StringLiteral→RootPlace→BorrowBegin→PrintString→BorrowEnd→Drop，false 无输出，
合流正常返回，不结束 incoming loan。这是已证实的 family 拒绝及物理/前端事实；后续窄 family
需要实际 proof，不把普通 body 已通过当新迁移。B2/B3 分别2/3独立 own 形参的字段条件，
四 main 实际局部构造/移交，A main 另有 fresh returned owner；仍需逐项独立核销。

## 2. R14/T03 实际反例

原 fixture205B SHA-256 `36b2422903f2e7a0189a254c047620566f410f464fa9bb3d74f2bb769505644f`；
现代 mandatory 双布局完整源条件/真实 Continue 最近内 header 的证明在 68af 已实际 Refine
（日志 SHA `5d56a591cfde5da999d518c14fb08bd076a1b1a914b7e01e9e2b80a9b9f5aa57`）。
旧强制路径原断言日志 SHA `e938f69550951440f6ee17f859dd1d571e0d6522bf0772e02bbbfbbfeca31e6e`。
本次只将原旧结构断言切到默认并认证真实 Refine，实际先通过发射认证，随后测试
`nested_continue_targets_the_inner_while_header` 在 `unit_lower_loop_tests.rs:454`
因 `nested entry must be a preheader` FAIL。现代证明允许入口是 outer header 本身及线性桥接，
不能保证旧路径的直接 preheader 拓扑；不能以现代语义正确证明旧结构形状已核销。
本地保留旧 forced 测试和现代 mandatory 对照，未删除/放宽、未关闭 R14 或 SPEC-0341。

## 3. 实际证据身份

原始 `cache/evidence/d10-fc7c3d8969b3-actual-20261228-122421/` 4记录的 stdout/stderr SHA
和实际 CG test binary 的文件内容均逐项复核，原样4个 source 字符串 SHA 也复核。原日志保留，
不重复构建或运行原生；不称诊断为全局通过。

| 项目 | 状态 | stdout SHA-256 | stderr SHA-256 |
|---|---|---|---|
| `01-cg-compile` | PASS | `45e2959bacd53651036495635546a3de88e56ea8c01e45b610afadc68b0234cd` | `34dff6c5b1a9d4101c3742ff9045d3731b6f5be8ae22200f6bd64cb75b2b23db` |
| `list-codegen` | PASS | `faed2b6b8b32fee5d61aec0124063f1f58f00f0c371f17321529756b6f7765b5` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `ssa::unit_lower::compatibility_census::r05_named_neighbors::full_residual::original_full_r05_sources_report_remaining_callers_and_callees` | OBSERVED | `c50d911805d5ba4747002938ca4a06ed7e78e4c6f1609f60c1f7a2c53707f946` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `ssa::unit_lower_loop_tests::nested_continue_targets_the_inner_while_header` | FAIL | `04dc529c39f0dadf3f7dca2e6c681febd45ca5bb3c1f5f446e1fdbb1acb7fadd` | `30d03595692a958424b64ab190f26df456fd45117079c5d28ba7e92e490374d5` |

CG test binary SHA-256：`eccbf28f0d247d2c6afffc5a4dfbc82506aeea73a399549fe44d1f78289c1d45`。


## 4. A/C inspect 与 B2/B3 sink 后继实际迁移（保留失败历史）

固定 `d05fbe26931deda8a2b3362196d59cf19ec14ae6` 初次执行 1/4 通过（两个新类型索引的实际 membership 单测试），strict inspect CG 以及 A/C 两个 Project 均 FAIL，native A/C 原始 stdout 虽一致但 inspect/main 仍各自 Compatibility，不核销。实际前端 `statement_falls_through` 仅给表达式等叶语句发布事实，不给 Block/ControlBody 发布独立值；inspect 原 gate 错将两个单子节点块要求为 Some(true)。后继 e207/fd2 保留 exact singleton、真实叶表达式继续、无 else、条件输出、清理与源身份；未改通用事实语义、未放宽路由断言。

固定实际 `caa18a87926067defa6163ce4dfb1db6322a4163`、tree `19117e5ae970d104499595fc3ef5e0f9bbd61204`，两种布局 CG 严格 inspect/sink 各一项 PASS：inspect 的 Shared formal 不被消费，sink 每个真实独立 Owned 形参的字段短借用结束、实际 Named owner Drop 后才比较；逐 4/8 条真假路径核对后续 owner 运输、真实输出、临时清理与 Unit return。四个完全相同原样的 Project 通过真实同对象发射与原生输出。仅核销 inspect A/C 和 sink B2/B3；**R05 四个 main 仍实际 Compatibility**，不重复统计旧 69ea 或 fc7 分母，不关闭 R05/R14/SPEC-0341。

| 原样 | 同对象实际 Ordinary Refine | 仍 Compatibility | 未分类 | native stdout SHA-256 / 长度 | 实际对象 file-id/字节；executable file-id/字节 |
|---|---|---|---:|---|---|
| R05-A | inspect(35..99), through(100..134), f(135..213) | main(214..311) | 0 | `a152222c6fdf0b938a1a8e27194f87a7f5edf21075826151379848885b9dea13` / 18 | `(16777230, 1261689894)`/7728；`(16777230, 1261689895)`/35016 |
| R05-C | inspect(35..99), sink(100..130), f(131..191) | main(192..258) | 0 | `3700b45719fdd4d7781a8291bfceffe114fda7f711014e66244c1620def96ca6` / 16 | `(16777230, 1261689919)`/7048；`(16777230, 1261689920)`/35000 |
| R05-B2 | sink(52..181), f(182..262) | main(263..337) | 0 | `51a53dc651032cf133a189122e65cb7bc88cabdaa70a4309567ab130016328da` / 24 | `(16777230, 1261689947)`/8632；`(16777230, 1261689948)`/35000 |
| R05-B3 | sink(72..261), f(262..364) | main(365..456) | 0 | `39898b897111c9bd3bbbd7f8f7df555d8a767e7340dd8e102240b4050c73fa9a` / 31 | `(16777230, 1261689973)`/10024；`(16777230, 1261689974)`/35096 |

合计 10 Refine / 4 Compatibility / 0 未分类，原样 Project source SHA-256 同 §1。日志记录实际物理文件身份及字节，测试的临时 object/executable 已正常清理，未宣称其内容 SHA。

`cache/evidence/d10-d05fbe26931d-actual-20261228-123740/`：实际 8 项执行记录（含 compile/list）；逐 stdout/stderr SHA-256 与实际 test binary 内容已复核。

| 项目（精确 selector 末段，目录中完整名） | 状态 | stdout SHA-256 | stderr SHA-256 |
|---|---|---|---|
| `01-cg-compile` | PASS | `609208501301775899df4dd7bb4374c06c0534c66a6672784c8a69aa75ca675c` | `bea28e3dcf4d694899cb7552ebee7839e5fb8172b65524a22cf39e7b1985d572` |
| `list-codegen` | PASS | `377458f01b35ec7c678cf8bdc498434b08425aba79060022ab9a88284cc24ad6` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `r05_typed_effect_membership_preserves_any_row_and_absence` | PASS | `3b4ad7e9563aeb89b571541c9b49b935b701a5532a6058bb022cc60c05b284ca` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `original_r05_shared_inspect_refines_actual_field_and_true_output` | FAIL | `cd37cfa9ca2acfa7c8e416249d7c3afc3f941ff7332276e494932aff7dfee5f1` | `78445473480791b4e12de6a7e068f90dcedc8c1199545c745abb3f03e2fb7c76` |
| `02-cli-compile` | PASS | `27290648d4218a2d2ad76ca4bd217f8f2f8f7b7c002bad7f3987de19ffabe48e` | `97eef681ec8137c84ee6c5490d8496239750fb05523ea136568ceaf4e96e9e83` |
| `list-kovenc` | PASS | `cce85e35c6a39e378f28252cc1689fd4444ecfac7185a1b370e13a9da1d3a61a` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `original_borrow_output_own_return_observes_actual_refine` | FAIL | `b1b70a2c1a6a76843b56c712a279bd51d084e36ef813ec0b677c84e2b4c04608` | `cb1b5319883d4406c63811590d61f1dbf40b44eb4da529f733ab40a9476689fe` |
| `original_repeated_short_borrow_observes_actual_refine` | FAIL | `3dbe82ddc55ef6d8b7b4c4bf35834bcd5e4fe3d095b344555ce18faa1deb7b51` | `682ecea7094eab2964b6619deabff8ef2663b882dfd35687a5b3819f55aec4a1` |

lang_codegen test binary SHA-256：`22bd0ae4704004d600fc016f1ffe7bbd438ae84bb278df299b1117cd4c6ca462`。

kovenc test binary SHA-256：`80939213cf2996027e698160778fa51546ee18ef7f11be82aabe9ffa910476f1`。

`cache/evidence/d10-caa18a879260-actual-20261228-124952/`：实际 10 项执行记录（含 compile/list）；逐 stdout/stderr SHA-256 与实际 test binary 内容已复核。

| 项目（精确 selector 末段，目录中完整名） | 状态 | stdout SHA-256 | stderr SHA-256 |
|---|---|---|---|
| `01-cg-compile` | PASS | `a3316d130f12457e121ca8c0bfae964ac11417766e777622c16c48ffaef0fbbf` | `9af972b0efc218ea4131eea7c983d5a1017fbc84e787e8be0bcf8810c9d4188f` |
| `list-codegen` | PASS | `9d5e7bfc3bb34295dad780d06147aaaee85376f1e3c2dc0effb12f3725d6ef4d` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `original_r05_shared_inspect_refines_actual_field_and_true_output` | PASS | `378584b878630ad764e3ffa82604dd495e9dff58866ff4aae657e576af157341` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `original_r05_owned_sinks_refine_each_actual_field_and_branch` | PASS | `a7f4fb63cee024283116ebb2e45120d277366c723e2af4a865d1afe4ca826611` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `02-cli-compile` | PASS | `bdb23b996564e159b47b1be725acf273f5b25aad3b6eece0540e3ef72b89d87c` | `9fdfde5e3f3f4a55d9aae11981dee55146884d8975248e3e7220aa8a4cd61fd0` |
| `list-kovenc` | PASS | `cce85e35c6a39e378f28252cc1689fd4444ecfac7185a1b370e13a9da1d3a61a` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `original_borrow_output_own_return_observes_actual_refine` | PASS | `4ce881ccd3f36a5b49909a60e558ad0631b7ce1b21663b8c88b934d4f6acc1fd` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `original_repeated_short_borrow_observes_actual_refine` | PASS | `02bde1eb47e5d85b55fb1338a6ea6e9708056243ea1dbe18da5376d67dba0a28` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `original_two_named_owner_prefix_observes_actual_refine` | PASS | `984b8e33ef128c7a5d8b7fb4ac92bd1a97ea6b6f64be2dcad2fe6f36fc49f0e1` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `original_three_named_owner_prefix_observes_actual_refine` | PASS | `81593fe4138a45277b0b6e602568cd66c015a027a951eb16b5cb974742b6435a` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |

lang_codegen test binary SHA-256：`4adcfa4a7d055f8dcb65a19b06c54ba92f825f8cb3aa5375c978f235e7363e76`。

kovenc test binary SHA-256：`3100c760b94badf3351310a51181cb7cf181ef06db4b3a6ca7cbe22472c89e21`。


## 5. C/B2/B3 三个 main 后继实际迁移

固定 `b3037765ce3ae3ff2a2a4be998593c70574b559d`、tree `042dedf10745cc47a118e145cd9fe7b9f8cbd0aa`，正常入口实测 5/5 PASS：source-qualified typed construction 唯一索引实际正例/缺失/重复控制 1，原三 main 的双布局严格 SSA/LLVM 1（严格原构造 Int→aggregate→HeapAllocate，真实 declaration f 实参次序、所有权移交、唯一独立 literal print loan/end/drop，原 owner 不被 caller 再次析构）；原三 Project 同对象真实输出/路由 3。未重复 §4 的 A/inspect/sink 物理门禁，A 返回 owner 的 main 仍是上批实际剩余项。

| 原样 | 实际 Ordinary Refine scope（SourceId0） | Compatibility / 未分类 | native stdout SHA-256 / 长度 | 实际对象 file-id/字节；executable file-id/字节 |
|---|---|---|---|---|
| R05-C | inspect(35..99), sink(100..130), f(131..191), main(192..258) | 0 / 0 | `3700b45719fdd4d7781a8291bfceffe114fda7f711014e66244c1620def96ca6` / 16 | `(16777230, 1261747942)`/7048；`(16777230, 1261747943)`/35000 |
| R05-B2 | sink(52..181), f(182..262), main(263..337) | 0 / 0 | `51a53dc651032cf133a189122e65cb7bc88cabdaa70a4309567ab130016328da` / 24 | `(16777230, 1261747968)`/8632；`(16777230, 1261747969)`/35000 |
| R05-B3 | sink(72..261), f(262..364), main(365..456) | 0 / 0 | `39898b897111c9bd3bbbd7f8f7df555d8a767e7340dd8e102240b4050c73fa9a` / 31 | `(16777230, 1261747993)`/10024；`(16777230, 1261747994)`/35096 |

三份实际合计10 Refine、0 Compatibility、0 未分类；R05 全四原样按各自最新固定实际证据为13 Refine/1 Compatibility（A main）/0未分类，来源不同树明示，不将未运行 A 称为新树通过。原样源 SHA 同 §1，未宣称临时对象内容 SHA。R14 原强制结构测试仍保留，未关闭 SPEC-0341。

`cache/evidence/d10-b3037765ce3a-actual-20261228-130440/`：实际 9 项执行记录（含 compile/list）；逐 stdout/stderr SHA-256 与实际 test binary 内容已复核。

| 项目（精确 selector 末段） | 状态 | stdout SHA-256 | stderr SHA-256 |
|---|---|---|---|
| `01-cg-compile` | PASS | `2ad4e534bdd588bfa2c0da0982f277106562ff867008d7c6eeb164e4ca933cbb` | `5094345ec4602bdf0c1f0b56643d9685ae4bc709611a06f5c92e1a32fea0a18f` |
| `list-codegen` | PASS | `e96234a44863d51d806b53d236f110802acd336f5f493256714a827163586502` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `r05_typed_constructors_preserve_actual_distinct_rows_and_refuse_duplicates` | PASS | `6d38b309859973077a08862f32f4a420119fa5b78245f56f0e0081ee198a5600` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `original_r05_local_owner_drivers_refine_exact_constructor_moves` | PASS | `808dec5f6f71810bf2824247f649bec5493ce4b5af00d54204ed847f48d97ca5` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `02-cli-compile` | PASS | `b86c36439883aaf4f7ad9ab938caebe7ab36642a7b7cf16725ef341b3b79789a` | `3de8c1ad6e63865609d27df134a197bcc73203caeed08635c7499edc7717f606` |
| `list-kovenc` | PASS | `cce85e35c6a39e378f28252cc1689fd4444ecfac7185a1b370e13a9da1d3a61a` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `original_repeated_short_borrow_observes_actual_refine` | PASS | `ecef8d6dd2c934a9eb58052d0a10a8ef06ba4b9d49eb21b3906faf02c86351c5` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `original_two_named_owner_prefix_observes_actual_refine` | PASS | `db953e4c17ee6256abecd868ff0e8168c17f4e08e1042e7c0dfcfa2ed339b560` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `original_three_named_owner_prefix_observes_actual_refine` | PASS | `6becbce702f17670128c875c5afd29361dd4c3d708c110d3a414ef04b4693061` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |

lang_codegen test binary SHA-256：`c9381de6f47a6716605613d8389cd68c67030d26ea851ee58586aea78205d990`。

kovenc test binary SHA-256：`2fccd034d92242ed987cf4e2ef0393acd3a940accd1e9a870b431185e41d2de3`。


## 6. A main 的 returned-owner 组合实际核销

固定 `314ae6e2ffa4b9c12ff42c805a691235c38af4e6`、tree `2f538d36caefac0cd00dd06c2bf55ed740e26c7e`，定向 **2/2 PASS**。原 A 两布局普通 Unit 实际 main/f Refine、SSA/LLVM，唯一 `Node(7)` 构造→f 实参实际消耗、同类型 owned 返回的新 SSA Value（不声称新物理分配）、其 `kept.n` 短 Shared loan/read/end/唯一 Drop 在比较前；不重复释放输入；true-only literal output 与 false 空路径严格通过。真实 Project 原样同对象输出 18 B exit0 exact，实际 SourceId0 Ordinary：inspect(35..99), through(100..134), f(135..213), main(214..311)，合计4 Refine、0 Compatibility、0 未分类。stdout SHA-256 `a152222c6fdf0b938a1a8e27194f87a7f5edf21075826151379848885b9dea13`；实际 object `(16777230, 1261790252)`/7736 B、executable `(16777230, 1261790253)`/35016 B（不伪造已清理临时文件的内容 SHA）。原样 source SHA 同 §1。

R05 四个明确原样局部核销：b303 的 C/B2/B3 实际10R0C0U 与314a的 A 实际4R0C0U，跨树分别记录共14R0C0U；后继仅新增 A exact family 及抽出原相同参数 proof，不改其余源/既有 oracle，未在314a 重跑 b303 三项。**不是最终同树全局普查、未交付**，R01、R07/R09 与旧消费者仍待、R14 forced 及现代 mandatory 保留，SPEC-0341 不关闭。

`cache/evidence/d10-314ae6e2ffa4-actual-20261228-131148/`：实际 6 项记录含 compile/list；逐 stdout/stderr SHA 和实际 test binary 内容已核对。

| 项目（完整名见原日志） | 状态 | stdout SHA-256 | stderr SHA-256 |
|---|---|---|---|
| `01-cg-compile` | PASS | `f9fc7208920c51025e2ee2588e1c7e23c03ea51508005a561f92b0963b1b568f` | `6e68d0fa6cea130ac9fbb0fe3e4e7da125b9e7a6a423e3fd38c524a890584dec` |
| `list-codegen` | PASS | `3fdddb5b5303553f09a064e4fd0fa24d93d8dbb122b22b032c0a16759e7fbe8e` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `original_r05_returned_owner_driver_refines_actual_result_custody` | PASS | `eb790bbb31f7d5adc869d86c8fa25d3dc05affc90e6f4e2d1794b1203a8f4ca2` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `02-cli-compile` | PASS | `34474d9936a612d583af2157a897a14db8f494725618a11cc3418a50de0a7a34` | `40144ceca07fe2b29ef640d435e03ef8d6837a104aa7cac4a768019ce6bbf8c7` |
| `list-kovenc` | PASS | `cce85e35c6a39e378f28252cc1689fd4444ecfac7185a1b370e13a9da1d3a61a` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `original_borrow_output_own_return_observes_actual_refine` | PASS | `1ee2837d7fa79718b99678866ffc614a2b1a25d88ea176ec134dfb341fde8d4c` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |

lang_codegen test binary SHA-256：`54ecedefee6516092608ac579f14851af0a7e588239d714e669e713f81ad27b0`。

kovenc test binary SHA-256：`28c4ac2a86a9ca2c679c51523be8d0112c28a3916d093aed0eeae94f12830e1f`。

# D10 R01 同根 String 转发剩余实际路由

> **性质**：固定树的真实定向诊断 · **状态**：历史 OBSERVED 1/1；后继固定树严格 3/3 PASS，原样闭合 · **读取时机**：R01 worker/main 消缺 · **唯一真源**：[D10 清单](unit-retirement-d10-checklist.md) 与固定实测日志

固定 `699183e06a86b5f8d853313645f8113747bd8754` tree `e663539b7feee3236e8a25c9056c2b78be9f8cac`，基线 main5fb。原始 Source166 B SHA `6af2a9fd4537b037bb78f50f407fdb2f21691aa12b9a6efe0a9cb382292ce074`，Project 添加实际 package 头178 B SHA `f33454c72f2cc241695c77a3f85b3d7c99e9d14108264d64e033d671caec414c`。原生5ed7已实际输出 `other\n` 6B，本诊断不重复 native，仅两布局每次完整一次正常 lower，实际 SSA/LLVM 验证。

| SourceId0 实际 actor | 两布局 route | 源与第一门禁 |
|---|---|---|
| worker12..53 | Compatibility | Shared String S3/S4，literal Int 1，zero drop/loan；真实 entry/signature/body/loop/temp/drops=true，family=false |
| forward54..107 | Refine | 既有实际 same-root Shared 转发保持严格，无重复 loan 结束 |
| main108..177 | Compatibility | 实际 call e8 两个独立 Temporary String e6/e7，真实 target/Value argument mapping/Shared loans；两布局 entry/signature/body/loop/temp/drops=true、family=false |

main 的实际 CallReturn(e8) 先依次 End b、a（preceding_drops=0，preceding_call_loan_ends=0、1），再按 b、a 精确 Temporary Drop，随后 Int比较和实际两正常边；true 独立 literal e12→print e13 的一个 Shared 短 loan，sole CallReturn Temporary Drop；false 无输出/清理。worker incoming Shared 本地既不读取、结束或释放。真实入口、forward 与 worker 之间各一实际 DirectCall 入边。

四个 residual actor 布局观测均真实 Compatibility，独立 forward两布局为 Refine；不是迁移通过或全局 census。R05 等旧证据分账，R14 原强制测试保留。

`cache/evidence/d10-699183e06a86-actual-20261228-133149/` 实际日志及 test binary SHA-256 逐项复核：

| 项目 | 状态 | stdout SHA-256 | stderr SHA-256 |
|---|---|---|---|
| `01-cg-compile` | PASS | `f16ee6af65a78afac02deac3cd7a8f9a0b6dcb9e5eda2e1658d70006321d4755` | `2e887a4338c8cb6cb61bdaa331eb58640070c4584a524e88b2a688ba53f22afd` |
| `list-codegen` | PASS | `6f1e67d64152ea366bf3b2cd1011146a8809b44cba850bf2ef842ff9cf8c0a10` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `original_r01_same_root_worker_main_report_actual_first_gate` | OBSERVED | `ae556fc7f387cb6da2be51eca37065664208322df8ae389fdcc5f5707e064385` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |

lang_codegen test binary SHA-256：`132b05d2f791bce1a83c00be11712e931c980acb861b1f7c333792d7347bc046`。

## 后继固定树：R01 三个原样 actor 实际迁移（2026-12-28 13:43 SGT）

固定本地 `b7ee00445a4e9881e917c5ca08bbe7dc3cc02cca`，tree `69ddba3f4d5762a0b2fb6e519c9322f55b28bf5f`，仍以 main5fb 为基线。严格定向 3/3 PASS：原始 166 B / 打包 178 B 与上节 SHA 完全相同。两布局实际完整普通 lower、SSA verifier、LLVM，三原样函数均实际 Refine；worker 两 incoming Shared 不 End/drop；main 两实参真实 Shared view/base 结束及 Temporary Drop，b、a 顺序不可交换，比较后 true 独立输出，false 空；同根 forward 保持旧物理断言。相邻三 Shared 与闭合算术等防止扩大窄 family 的控制通过。

真实 Project 单次发射（SourceId0 / SourceUnitId17）的最终角色 Ordinary 三行：

| FunctionId / 来源 | route | 实际调用关系 |
|---|---|---|
| (0,0) worker d336 / 12..53 | Refine | forward(0,1) 指令0，源码95..107 |
| (0,1) forward d337 / 54..107 | Refine | main(0,2) 指令6，源码131..148 |
| (0,2) main d338 / 108..177 | Refine | 入口，无 incoming |

同一实际 object ID `(16777230,1261992220)` 5944 B → executable `(16777230,1261992221)` 34760 B；exit0，exact stdout 6 B `other\n`，Refine3 / Compatibility0 / 未分类0。只核销这一真实原样及邻控；不把固定语料归零当所有合法消费者的退休证明，不关闭 SPEC-0341。上节历史4 residual与R05/R06等固定树分账，R14强制 `nested_continue` 原 oracle 仍保留。

`cache/evidence/d10-b7ee00445a4e-actual-20261228-134122/` 全7条日志及2个实际 test binary 哈希复核：

| 项目 | 状态 | stdout SHA-256 | stderr SHA-256 |
|---|---|---|---|
| `01-cg-compile` | PASS | `a207b3c0937d5ed17cd99c6ffbd3a23b7128b70a656fba98d3b61987fcdd2296` | `763d5d317bf4155ac33bd16d2843ead5bb0b1abbc70823c8be481dd743644194` |
| `list-codegen` | PASS | `d8dbf7a197209fa0e2475556e78da716be778f7cba6eba8b755cc491ba72ca85` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `original_r01_worker_main_refine_actual_temporary_borrow_and_drop_order` | PASS | `8f280fc8664f70c96c27c3298b017c2fe6c89178d2a2f78f4b92aa84c4ad0587` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `unused_shared_non_scalar_literal_signatures_refine_without_a_broad_gate` | PASS | `406767a1565b309d7f3ee2753c64ea6effc04feb0b0328e029bdc020898bbd4e` | `e02c4fff436251f73da0e8f68d9ef01b233471fdb752fb3af0a99e326acca1b0` |
| `02-cli-compile` | PASS | `963930aef5cbc8706cecd2bd3ba2f7ccbef9a388b0788f43e6e8bd265d3c6703` | `286d6ae606538373d797d46ace1f618aa88994457c17dc00b2deb10592064c61` |
| `list-kovenc` | PASS | `cce85e35c6a39e378f28252cc1689fd4444ecfac7185a1b370e13a9da1d3a61a` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `original_same_root_string_forward_observes_actual_refine` | PASS | `2ce644f522733975de03be087b2ebaeea10dab13a0084f2509c8dbf1b6c9ec58` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |

`lang_codegen` test binary SHA-256 `228f082b476ec8c1e88d94ca4a01f2c2f2456df3887751b0798fb0152b6a1ef7`；`kovenc` test binary SHA-256 `b777662e92bae9deae3d4c1bb51b147a775af613ff466d391abb1ba3c26808a6`。

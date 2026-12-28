# D10 R03/R04 实际核销证据

> **性质**：专项目标的实际验证记录 · **状态**：本地已验、未交付 · **读取时机**：R03/R04 消缺及真实入口剩余消费者核对 · **唯一真源**：[D10 剩余核销清单](unit-retirement-d10-checklist.md) 和下列固定树、执行日志哈希

## 1. 固定身份与验证范围

2026-12-28 CST 串行验收，固定源码 `8de0540a95d5003aecca9ead62dba80a626fed48`，
tree `0b1c120a4c738e921790314004133b821ea64d92`，基于当时 official main
`5fb316e3d810f155a04054ea477a67159670fd36`。R01/R02 已验账本 `53e822dc7db308ed7d96eab0ee3a02a36131c2c8`；
R03/R04 精确子候选合流，无 E2/E3 后续未合代码、Guide/ABI 扩大或 FE 新语言合同。
本次复用原 ca048 已确认的四份真实合法 Project 源及原始物理控制，不再测迁移前 route。
也未重复运行 R01/R02 已验的 5/5 或旧 ca048 的 8/8；不同树各自分母独立。

- 两次 Cargo 定向构建：`cargo test --locked --offline -p lang-codegen --lib --no-run --message-format=json`
  及 `cargo test --locked --offline -p lang-cli --features project-route-observation-test-support --bin kovenc --no-run --message-format=json`；
  实际选定 artifact，test listing 两项通过，两个构建退出 0。
- 12/12 精确测试（CG 8、仅测试 feature 的真实 Project 4）通过。实际测试 stdout/stderr 32 哈希
  （2 个构建、2 个 listing、12 个选择器）均与保留日志一致。
- R03 复用普通非泛型 Borrow Int/Borrow String 标量 block，两个未用 Shared String 组合严格 SSA/LLVM
  双布局验证，incoming Shared loan provenance 不改变；保留有限 grammar，不放宽其他 call、borrow 或资源。
- R04 两个非泛型窄 family：三 distinct same-concrete nonresource MoveOnly Value 参数，返回真实第三参数；
  真实 Entry drop b→a；unused own String + Borrow text + literal，Entry drop 后实际 StringConcat、
  RHS Temporary drop 后返回 fresh owner；不结束或释放 incoming Shared。双布局严格 SSA/LLVM，
  两个各实际 emission route Refine。实际 Unit 行的身份、顺序、重复缺失及错模式负控和错 origin、
  额外普通/conditional emission row 负控全部通过。

## 2. 同对象的真实 Project 结果

| 原样 | 实际 target（Unit source/item、span） | 实际 main（Unit source/item、span） | 真实入边（span） | object/executable B；stdout B |
|---|---|---|---|---|
| R03 unused-shared-compound | Refine 17/1，12..88 | Compatibility 17/2，89..166 | main→f 112..121、130..140 | 6048/34648；3 |
| R03 unused-shared-loop | Refine 17/1，12..119 | Compatibility 17/2，120..196 | main→f 143..152、161..170 | 6152/34648；3 |
| R04 two-entry-owner-return | Refine 17/1，26..88 | Compatibility 17/3，89..165 | main→f 121..146 | 6152/34776；5 |
| R04 unrelated-owned-string-concat | Refine 17/0，12..72 | Refine 17/2，73..162 | main→f 119..144 | 7472/34744；11 |

四个原样实际退出 0，stdout 字节分别与 `ok\n`、`ok\n`、`kept\n`、`basex\nbase\n` 精确相符。
同个已验证 object 进行记录、链接和实际执行；每项都有真实 SourceEvidence、DirectCall、FunctionId，
不是由输出推断 route。四个程序的独立总分母：**8 个 emitted 函数，5 Refine、3 Compatibility、0 未分类**。
三份 main 仍为独立合法 Compatibility 消费者，后续逐例核销；未可据此声明整个 D10 R03/R04 大类或全部合法组合完成。
旧 R01/R02 固定树 3 Refine/2 Compatibility/0 未分类仍在清单 §7，不能跨树合计为当前全局 census。

## 3. 可复核日志与实际 artifact

原始执行日志、编译 JSON、identity.json、results.json 与 historical-not-rerun.json 保留于本地
`cache/evidence/d10-8de0540a95d5-actual-20261228-103345/`，不提交大量输出日志。
两编译所选定 artifact 的实际 SHA-256 与 Cargo JSON manifest/source 均复核同固定工作树。

| 构建证明 | 实际 Cargo JSON SHA-256 | 选定测试程序 SHA-256 |
|---|---|---|
| lang-codegen / lib | `7d5b561abe083018035074b1113a8c0e3cb0794be4e2a9ea750943fec11cfba1` | `b4154cd374d7f5f04be48b2c12bea613af8deb17fef003718e22a743f73b85e2` |
| lang-cli / kovenc | `b5dc63f1401db57d4093ea46b36dd3397be26741381fb0b275e05cb03ddf5924` | `e212436058dc9d450fc4bd079321e8ba965b23f395de46b8181fbc366396a602` |

以下每个实际测试均在对应 artifact 的 listing 存在且精确选择一项，并执行成功 1/1。
所有测试 stderr 为空，SHA-256 `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855`。

| 精确选择器（模块路径保留在 results.json） | stdout 日志 SHA-256 |
|---|---|
| `ordinary_scalar_bare_loop_routes_without_nullable_anchor` | `8bbe4ba262964cbd6c647a8c3c40003f55eaa60a8f53249a11df07c40b468507` |
| `ordinary_local_compound_assignment_does_not_require_a_refine_anchor` | `7e6394ca9378a128082397e1841fbaa4c078df039509a9a20afd2886e6300199` |
| `actual_r04_entry_and_binary_rows_reject_wrong_identity_order_and_modes` | `4bac557ce13b16c0d99bd0f89f70af68aaf36f3ebf5c9834415f37132ebbbc57` |
| `actual_r04_expression_points_reject_extra_and_conditional_rows` | `fac1edb2f7a4a206c13fdf487fd2dbbf333d7c6a264eb53fc6ceeefa92eeb45d` |
| `original_two_entry_drops_retire_only_two_actual_formals` | `5026466b724250d3c0992226ccf9f49b0a93340edcc8bf285b40d8e876bb18a1` |
| `original_unrelated_string_owner_retires_before_actual_concat` | `45188e70222a13bfc7b3d578943974138db89487c02f06747dc4c1e0ecf6d3e6` |
| `ordinary_concrete_owner_return_preserves_actual_input_after_an_independent_entry_drop` | `526ac5e794beb40990a5663f651ee1b1969f9749352b233f8b8939182a2b3fc6` |
| `ordinary_string_concat_reads_owned_operands_before_their_exact_retirement` | `b9b1bd1cd4acf89008037917e5ba6b79696a10859e624b5e5bbe983e21433bf7` |
| `original_unused_shared_compound_observes_actual_refine` | `4d5c3e50a7f07004b7cb497359b5047459eae229c9efa3810842693bf24a25b2` |
| `original_unused_shared_loop_observes_actual_refine` | `b8840a731d290d945b10dbc4ef01c8bd79677db98998d77a9a3fa45860a41ec5` |
| `original_two_entry_owner_return_observes_actual_refine` | `8d97f19a68bd4f277a606199c9fb4f613af5db90ae282bbb89ae8cee7976c0a6` |
| `original_unrelated_owned_string_concat_observes_actual_refine` | `c5abc8d4bc93b29b0d636ceab048c1697faaecd5eb4ace3dfe01644b4874ae18` |


目前未运行完整工作区 check/Clippy、全量语料、正式双入口双平台 CI，未推送、未合入 main。
本记录为实测树后的文档-only 更新，不需要重跑相同测试；保持生产 fallback，R05–R17、剩余合法调用者、
有效强制旧入口测试和公共设施按清单继续独立核销。严禁用固定有界分母归零代替 SPEC-0341 最终退役门。

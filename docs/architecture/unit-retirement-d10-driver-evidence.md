# D10 R03/R04 三调用方的定向迁移验收（部分通过）

> **性质**：固定源码的真实定向结果 · **状态**：2 PASS / 2 FAIL，本地未交付 · **读取时机**：三份原样调用方剩余核销 · **唯一真源**：[D10 剩余清单](unit-retirement-d10-checklist.md) 与本页固定实测记录

## 1. 实测树及结论

2026-12-28 CST 串行候选 `0da3329976dbf0cd1d33990b6033761c2cfffd38`，
tree `4e89231490125ee658e161c81804ea5b1435ccd4`，基于当时 official main
`5fb316e3d810f155a04054ea477a67159670fd36`。两个定向测试 binary 构建和 listing 均通过；
四个执行 selector 实际 2 PASS / 2 FAIL。三个同对象 Project 都实际编译、链接、执行且 stdout
逐字节符合预期，但 compound 的路由验收失败，不能称三例迁移通过。未修改旧证据树或重复执行
R01/R02 5/5、R03/R04 f 12/12、R07 9/9、R05/R06 诊断 2/2。

| Project | 精确普通 f / main 的 source 0 span | 真实分流（两函数） | 同对象 / 可执行 B | 精确 stdout / exit | 验收 |
|---|---|---|---|---|---|
| unused-shared-compound | 12..88 / 89..166 | Refine / Compatibility | 6048 / 34648 | `ok\n` 3B / 0 | FAIL（main route） |
| unused-shared-loop | 12..119 / 120..196 | Refine / Refine | 6120 / 34648 | `ok\n` 3B / 0 | PASS |
| two-entry-owner-return | 26..88 / 89..165 | Refine / Refine | 6152 / 34776 | `kept\n` 5B / 0 | PASS |

全部 Project 发射真实 route 5 Refine、1 Compatibility、0 未分类（其中两个 PASS Project 的
4 Refine）；不与以前独立树分母相加。两成功 selector 完成 source/call oracle 的负控和唯一入口断言；
compound 在 main 路由断言失败，不能给随后 oracle 负控记 PASS。三份实际源及入边都来自同一
verified object 的 Project receipt（SourceUnitId(17)、SourceId(0)、main 物理 (0,1)、f (0,0)）。
compound 两入边 112..121、130..140，loop 两入边 143..152、161..170，Node 单入边 121..146，
均为实际 DirectCall。原 f/派生 main 的源码及期待输出不改，保留先前账本的源身份。

## 2. CG 严格门的实际失败边界

`original_three_d10_drivers_report_actual_route_and_ownership_receipts` 在首份 compound 原样
实际整 Unit SSA 与 LLVM 验证之后，唯一 source-qualified main key 的实际 route 为
Compatibility，预期 Refine，断言失败（rc=101，
`r03_r04_drivers.rs:383`）。未执行该份 physical assertion，以及后续布局/loop/Node
CG subcases；绝不能以 Project 通过补记 CG 物理通过。实际 stdout/trace 包含两次 f 实参合同及
实际 CallReturn 事实；第二次 f(-1, "b") 与第一次 f(4, "a") 的 Scalar 临时 end rows 不同，
后续源修复需保持实际 checked proof，不凭相同类型推定 end。这是失败定位，不是根因已确认。
compound 原生输出正确不能代替 route 或 physical gate；应保留唯一实际失败并定向修复，再完成
尚未执行的 CG subcases。

## 3. 精确执行证据

原始 identity.json、results.json、Cargo JSON、列表与执行日志保留于
`cache/evidence/d10-0da3329976db-actual-20261228-113955/`。实际八记录 16 项
stdout/stderr SHA-256 与两个选定 binary 的文件内容均独立复核匹配。以下记录构建与执行日志，
不提交原始大日志；listing 中四 selector 恰好一次。

| 项目 | 状态 | stdout SHA-256 | stderr SHA-256 |
|---|---|---|---|
| `01-cg-compile` | PASS | `c3a2338f2d4a905c9198995cb814af4ef4e641336548716763f1c8e3c8d32e50` | `6676f3d2a98a089fdc8dccd794ba78916f880dbb2709b10e68fd221ab6afd4fc` |
| `list-codegen` | PASS | `64b5f5ff58eb9872d3eba184cae987b3d880fb1760c19671228a47e123618e86` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `original_three_d10_drivers_report_actual_route_and_ownership_receipts` | FAIL | `fedd8a3e884a12f77a697b8da96994cc6a3d7efbdbcc37808f441276113ee3fc` | `e895ad50ed382a603daf2304535c31cb6e50cbe7c517a73c9e98c9b7aff53b71` |
| `02-cli-compile` | PASS | `daf7f55cf3f99986ae90bba39626e8dcb82046fe085404839aa804135cb0773d` | `2ef986581e378bd9e0d272bd8898043dd92f54082bca5a2b6d4a4b578e23c03c` |
| `list-kovenc` | PASS | `b62937cd51fb30530e67b89f6856703257ddede4cf0d42b60a789cdcf80d821d` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `original_unused_shared_compound_observes_actual_refine` | FAIL | `778b8750c9e5e6fd9366d15806db4cffe16181f7e1fb208c549d4ce0f8663dfe` | `7abae3c0a3d9285099a75e84d45328f7def77cae914e664d49250c55ff873ce8` |
| `original_unused_shared_loop_observes_actual_refine` | PASS | `357ae64cc9708e9221faa1e0fe2cac50f19cdbbd5206172666fbc9ae5ca22170` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| `original_two_entry_owner_return_observes_actual_refine` | PASS | `206b3c2c492475aae0da69c2690cba4bbca888e6fe12931f766271d7e0f7b53b` | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |

实际 lang-codegen test binary SHA-256 `a4a65ec2c296577a49abeed118eb2caec8230f859733454954ee2389aa793f01`；
lang-cli kovenc test binary SHA-256 `24086bbc5cd72eee7c16e469e23683ef45d5b403b5199478951732c855a34202`。

保留各历史固定树实证及现行门禁；未运行全量语料、正式双入口/双宿主 CI，未推送、未合并，
不能宣布整个 R03/R04 调用方迁移完成或 D10/SPEC-0341 退役。

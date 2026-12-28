# D10 R05/R06 原样邻控的真实路由诊断

> **性质**：当前首门禁定位的实际证据 · **状态**：OBSERVED，本地未交付、未迁移 · **读取时机**：D10 R05/R06 残留合法 Compatibility 路由消缺 · **唯一真源**：[D10 剩余清单](unit-retirement-d10-checklist.md) 与本页真实定向日志

## 1. 精确源码与验证范围

2026-12-28 CST 串行实际候选 `fb58fc45c42d0879ffa6a9a8fcbfa2a2b5b34754`，
tree `c3ada238352468b1e84a0a770a003310fa2947fe`，基于当时 official main
`5fb316e3d810f155a04054ea477a67159670fd36`。候选仅合流先前独立静审的两个测试诊断
`4309228e5c830dae2363e10b67686303f0734711` 与 `26c5aa7f14341476dc7fb3f11bc0b0347504c0bf`，
保持前述 R07 与三 main 的实际证据、生产实现与原物理负控不变。

一次真实 lang-codegen lib 定向构建与 listing 通过，两个 ignored exact selector 各 1/1 实际
执行成功，状态为 **OBSERVED**，非生产迁移验收。各个诊断使用实际普通 Unit lowering，不强制路径，
独立 root/memory 两种布局的完整 SSA/LLVM 验证均通过；真实 source-qualified f 与实际完成 route
key 在完整程序中唯一。每项仍为 Compatibility；两个 selector 共 12 份布局观察，只计所检查的 f，
不是全部 emitted function census 或 native Project 计数。原正/负控测试未重复运行或改断言。

原样从 `refine_subset_tests/named_class_borrow.rs`、`routing.rs`、`temporary_sequential_for/factory_array_unit_return.rs`
的既有末尾邻控提取。保留旧 `route` 添加的 package p 首部及原 replacement/trim，不另造近似用例。

| 原样 | 包装源 B；SHA-256 | 实际 source 0 的 f Span | 两布局实际首拒 |
|---|---|---|---|
| R05 repeat-short-borrow | 190；`2aaefbdbbedf5ceb1a0bada717e66276b1a0f9fbee98fef8126ab4228ab072ee` | 129..189 | family |
| R05 borrow-output-own-return | 212；`258c38769a4eb03b411e506ac2435251e3fe6dc6f07fe5e0bbb01c15257f5789` | 133..211 | family |
| R05 two-owners-prefix | 261；`b8f786566daa1ce257f7651ca553e7edce2648ba68c0778bd545618a5970770e` | 180..260 | family |
| R05 three-owners-prefix | 363；`0f66848d11e73c9d1a2ac9fa31fd3a311b5b48482c25fdf53a72444bf454e11a` | 260..362 | family |
| R06 prefixed-projection-break | 337；`218fa4c7d2d6051f9048c9ee3414ed2bc5d576b1b857b85fb83931f933b7d4c5` | 182..337 | body |
| R06 nested-scalar-producer | 445；`ad92a7d52e1aad6d001d022167678f2b44ee949c514b3027f603d34785951fe1` | 162..386 | temporary |

## 2. R05 实际四原样：仅 family 拒绝

全部八布局 trace 均为 entry=true，signature=true、body=true、accepted=false，
loop/temporary/drops=true、family=false，实际 boundary subset-and-fallback-rejected，
完成 route=Compatibility。具体通过的资格不等于完整 Refine 投递凭据；还需独立有界迁移。
两布局均保存真实 typed call/ownership contract、delivery、loan、end、drop 及物理 CFG，以下是
根布局示例（源码坐标、实际 owner/call 来源；不以相同类型替代身份）。

- repeat-short-borrow：`inspect(n)` 两调用 span 156..166、168..178，实际物理不同 Loan0、Loan1；
  `sink(n)` span 180..187 实际 Value0 移交；scoped drops 为空。
- borrow-output-own-return：inspect 160..170，实际 Loan0；中间打印临时 literal origin 180..189
  有独一 CallReturn temporary drop；through 199..209 接实际 Value0，返回不同实际 Value2。
- two-owners-prefix：仅打印临时 literal drop（origin 222..230）；sink span 233..258
  以 Value0、Value1 的 formal 顺序真实调用。
- three-owners-prefix：仅打印临时 literal drop（origin 312..320）；sink span 323..360
  以 Value0、Value1、Value2 的 formal 顺序真实调用。不能按源码 named-argument 顺序推定 ABI。

## 3. R06 实际两原样：分别 body 与 temporary

- prefixed-projection-break：实际 entry/signature=true，body=false；loop、temporary、drop、family
  后续均未咨询（None），不是后四门因果失败。两布局实际三层 typed field 身份、make/missing 调用，
  旧 lowering 物理 loan 链 Loan5→6→7，root 为实际 make owner Value16；物理 Drop ordinal22，
  所有端点结束后清理，原有 Break/投影测试保持不变。
- nested-scalar-producer：entry/signature/body=true、loop=true，temporary=false；drop/family 未咨询。
  provider `make(7,pick())` 源 span 208..223、source unit0 expr16、真实 Array temporary iteration；
  actual gate source-expression/loop-body=true、joined-source/transfer-exits=false、
  owned-factory/provider-exits/provider-cleanup=true、scalar typed argument 与 exact Borrow loan/end=true，
  scalar-arguments/standalone-anchor=false。实际 f→make/f→pick/pick→other 同源 DirectCall 已证实。
  此定位不授权一般递归或 nested producer 的效果推断，也不把后序未咨询门记为失败。

## 4. 精确执行证据

原始 identity.json、results.json、Cargo JSON、列表与执行日志保留于
`cache/evidence/d10-fb58fc45c42d-actual-20261228-111712/`；实际四记录的 stdout/stderr 8 项
SHA-256、选定 artifact SHA-256 与 manifest/source 路径均复核同固定源码，两 selector 在实际 listing
且执行 1/1。未提交大日志，以下为实际哈希。

| 项目 | stdout 日志 SHA-256 |
|---|---|
| lang-codegen lib Cargo JSON | `01920d5d10bc3d7489935ff8e662ab1c2bed546fec7608ae39f4cfebbc65ab60` |
| 实际 codegen listing | `64b5f5ff58eb9872d3eba184cae987b3d880fb1760c19671228a47e123618e86` |
| `original_named_owner_neighbors_report_actual_route_and_receipts`（OBSERVED） | `076543f0644157afdb1e2482e1514648f9e6c6c3001fc14f21034091851d8227` |
| `original_projection_and_nested_factory_report_actual_route_and_receipts`（OBSERVED） | `0d70d1756bcc8667d255b97b78e7ed6ae884d1b4cdc9131f2a5cb4957725946c` |

实际 codegen test binary SHA-256 `1820e7e815c80a445b9c98229626745644fa9d01fd049d02f33e9416e70b4d79`；
两个执行与 listing 的 stderr 空，SHA-256 `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855`。

前述 R01/R02 5/5、R03/R04 12/12 与 R07 9/9（57 真正 Refine）保持各自固定树证据，
三 main 诊断仍留在其独立记录。本次不重复任何既验 gate，不与九份 Project 或旧 8/8、普通/canonical
分母相加。未运行全量语料、native/Project 双入口、正式双平台 CI，未推送、未合并，不能宣布迁移或全局退役。

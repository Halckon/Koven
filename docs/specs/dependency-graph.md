# Spec 依赖图

> **性质**：生成物（勿手改） · **状态**：current · **读取时机**：追溯 Spec 依赖拓扑时 · **唯一真源**：各 Spec 正文

由 `scripts/gen_spec_dag.py` 生成；只画拓扑结构，不含验收状态；状态见[README](README.md)。
重建时机：guide 版本启用或新增/迁移 draft Spec。
SVG 版本：[dependency-graph.svg](dependency-graph.svg)。

```mermaid
flowchart TD
ARCH(("已完成<br/>archive 1316 份"))
subgraph Gactive["现行 active"]
  S0341["S0341<br/>D10 统一 compilation-unit 检查与代码生成管线"]
  S1043["S1043<br/>单个 Int 快照闭包的同步一跳移交与可观察原生验收"]
  S1335["S1335<br/>E5 第三轮复审：上轮未查范围"]
  S1336["S1336<br/>View 的 Copyable 元素下标与 List 一致"]
  S1337["S1337<br/>并发 println 与多线程 abort 的输出"]
  S1338["S1338<br/>同包不同文件的同名 private 与泛型 enum 值形式 case"]
  S1339["S1339<br/>有符号整数 MIN_VALUE.checkedRem(-1) 与 % 溢出语义对齐"]
  S1340["S1340<br/>无主体 when 条件分支与续流智能窄化"]
  S1341["S1341<br/>非 Equatable 枚举在 when 中允许单元 case 值条件"]
  S1408["S1408<br/>C1 可空资源局部条件消费至词法清理"]
  S1446["S1446<br/>CF-01 外层普通 guard 的互补资源退出"]
  S1447["S1447<br/>LP-01 两个不变外层 owner 与 fresh carrier 的裸 Return"]
  S1448["S1448<br/>CB-01/CB-02 预绑定选择回调的重复 Map 同步调用"]
  S1449["S1449<br/>LP-01 两个不变外层 owner 与 fresh carrier 的裸 Break"]
  S1450["S1450<br/>LP-01 两个不变外层 owner 的 common-tail Borrow 与 guarded Continue"]
  S1451["S1451<br/>Held 循环内两个独立 Shared print 的反序短借用"]
  S1452["S1452<br/>K02 整根转移与实例归属"]
  S1453["S1453<br/>K02 整根转移后的拒绝与回退"]
  S1454["S1454<br/>K02 只读对照核验历史移动标签角色"]
  S1455["S1455<br/>K03 连续独占调用与倒序具名实参"]
  S1456["S1456<br/>K02 分开报告清理核对和未发布清理"]
  S1457["S1457<br/>K04 when 路径的投影与原生析构"]
  S1458["S1458<br/>K02 双入口和随机差分核对清理证据"]
  S1460["S1460<br/>K02 跨文件声明变更与覆盖撤回"]
  S1461["S1461<br/>K02 发散调用的词法清理边界"]
  S1462["S1462<br/>K02 发散前的纯内存值释放"]
  S1464["S1464<br/>K02 逐文件核对缺报和未比较状态"]
  S1465["S1465<br/>K02 单文件排除与完整项目装配"]
  S1466["S1466<br/>K02 同进程核对影子报告的覆盖范围"]
  S1467["S1467<br/>K02 原拒绝单元诊断复核与整体回退"]
  S1468["S1468<br/>K02 跨文件项目与构建入口回退"]
  S1469["S1469<br/>K02 工时评审窗口的历史连续性"]
  S1470["S1470<br/>K03 第二次调用的同根冲突归属"]
  S1471["S1471<br/>K04 选择分支的静态清理归属"]
  S1472["S1472<br/>K02 单块清理的槽位与符号完整性"]
  S1474["S1474<br/>K02 单块清理与同轮声明归属"]
  S1475["S1475<br/>K02 直线整值移出诊断的实参与形参归属"]
  S1476["S1476<br/>K02 独立回放凭据与原函数绑定"]
  S1477["S1477<br/>K02 生成样本逐次移出与正式诊断核销"]
  S1479["S1479<br/>K02 接管评审的收益与独立回放联合核对"]
  S1480["S1480<br/>K02 离线独立构造整单元移出诊断"]
  S1481["S1481<br/>K02 双文件具名交付的离线诊断与双入口核对"]
  S1482["S1482<br/>K02 直线整根转移与失败写入诊断候选"]
  S1483["S1483<br/>K02 局部声明失败后的多诊断恢复"]
  S1484["S1484<br/>K02 同槽纯移动值的释放计数"]
  S1485["S1485<br/>K02 多错求值顺序与来源角色"]
  S1486["S1486<br/>K02 随机差分的目标函数覆盖"]
  S1487["S1487<br/>K02 只读对照的产物来源核验"]
  S1488["S1488<br/>K02 同签名调用的声明与实参归属"]
  S1491["S1491<br/>只读游标的有界直接借用调用换绑"]
  S1492["S1492<br/>CB-01/CB-02 预绑定 Map 回调的有界 Refine 消费"]
  S1493["S1493<br/>BR-X02 同根普通词法派生借用后接只读游标"]
end
subgraph Gdrafts_v0107["v0.107（draft）"]
  S1595["S1595<br/>IO-S3 文件元数据与目录创建"]
end
subgraph Gdrafts_v043["v0.43（draft）"]
  S0292["S0292<br/>链内立即消费序列与 owned 结果"]
end
subgraph Gdrafts_v044["v0.44（draft）"]
  S0334["S0334<br/>String nullable 表示与 Map 组合 ABI 前置"]
  S0335["S0335<br/>Map Borrow 结果的 caller continuation 证明"]
  S0336["S0336<br/>Single 函数值的 owned Map 结果交付"]
  S0337["S0337<br/>Single Map 条件结果与重绑 owner 运输"]
  S0338["S0338<br/>Never 条件的普通求值与 provider 不获取"]
  S0339["S0339<br/>Unit 值实参与待决调用求值"]
  S0340["S0340<br/>名义类型 nullable retest view 的普通读取"]
end
S0341 --> S1339
S0341 --> S1340
S0341 --> S1341
S0341 --> S1447
S0341 --> S1448
S0341 --> S1449
S0341 --> S1450
S0341 --> S1451
S0341 --> S1491
S0341 --> S1493
S1335 --> S1337
S1335 --> S1338
S1408 --> S1446
S1448 --> S1492
S1456 --> S1458
S1456 --> S1464
S1458 --> S1460
S1461 --> S1462
S1464 --> S1466
ARCH --> S0292
ARCH --> S0334
ARCH --> S0335
ARCH --> S0336
ARCH --> S0337
ARCH --> S0338
ARCH --> S0339
ARCH --> S0340
ARCH --> S0341
ARCH --> S1043
ARCH --> S1335
ARCH --> S1336
ARCH --> S1339
ARCH --> S1340
ARCH --> S1341
ARCH --> S1408
ARCH --> S1446
ARCH --> S1447
ARCH --> S1448
ARCH --> S1452
ARCH --> S1453
ARCH --> S1454
ARCH --> S1455
ARCH --> S1456
ARCH --> S1457
ARCH --> S1461
ARCH --> S1465
ARCH --> S1467
ARCH --> S1468
ARCH --> S1469
ARCH --> S1470
ARCH --> S1471
ARCH --> S1472
ARCH --> S1474
ARCH --> S1475
ARCH --> S1476
ARCH --> S1477
ARCH --> S1479
ARCH --> S1480
ARCH --> S1481
ARCH --> S1482
ARCH --> S1483
ARCH --> S1484
ARCH --> S1485
ARCH --> S1486
ARCH --> S1487
ARCH --> S1488
ARCH --> S1491
ARCH --> S1492
ARCH --> S1493
ARCH --> S1595
```

## 节点链接

| 节点 | 分区 | 文档 |
|---|---|---|
| SPEC-0341 | active | [0341-shared-lowering-core.md](active/0341-shared-lowering-core.md) |
| SPEC-1043 | active | [1043-scoped-owned-int-snapshot-relay.md](active/1043-scoped-owned-int-snapshot-relay.md) |
| SPEC-1335 | active | [1335-e5-third-layered-review.md](active/1335-e5-third-layered-review.md) |
| SPEC-1336 | active | [1336-view-copyable-index.md](active/1336-view-copyable-index.md) |
| SPEC-1337 | active | [1337-concurrent-output.md](active/1337-concurrent-output.md) |
| SPEC-1338 | active | [1338-file-private-names-enum-when.md](active/1338-file-private-names-enum-when.md) |
| SPEC-1339 | active | [1339-signed-min-rem-overflow.md](active/1339-signed-min-rem-overflow.md) |
| SPEC-1340 | active | [1340-subjectless-when-narrowing.md](active/1340-subjectless-when-narrowing.md) |
| SPEC-1341 | active | [1341-non-equatable-enum-unit-case-when.md](active/1341-non-equatable-enum-unit-case-when.md) |
| SPEC-1408 | active | [1408-c1-nullable-lexical-resource.md](active/1408-c1-nullable-lexical-resource.md) |
| SPEC-1446 | active | [1446-cf-guarded-complementary-resource.md](active/1446-cf-guarded-complementary-resource.md) |
| SPEC-1447 | active | [1447-lp01-two-invariant-outer-return.md](active/1447-lp01-two-invariant-outer-return.md) |
| SPEC-1448 | active | [1448-cb-retained-map-choice.md](active/1448-cb-retained-map-choice.md) |
| SPEC-1449 | active | [1449-lp01-two-invariant-outer-break.md](active/1449-lp01-two-invariant-outer-break.md) |
| SPEC-1450 | active | [1450-lp01-two-invariant-outer-common-borrow.md](active/1450-lp01-two-invariant-outer-common-borrow.md) |
| SPEC-1451 | active | [1451-held-loop-reversed-shared-prints.md](active/1451-held-loop-reversed-shared-prints.md) |
| SPEC-1452 | active | [1452-k02-resource-relocation.md](active/1452-k02-resource-relocation.md) |
| SPEC-1453 | active | [1453-k02-relocation-rejection.md](active/1453-k02-relocation-rejection.md) |
| SPEC-1454 | active | [1454-k02-prior-label-role.md](active/1454-k02-prior-label-role.md) |
| SPEC-1455 | active | [1455-k03-named-inout.md](active/1455-k03-named-inout.md) |
| SPEC-1456 | active | [1456-k02-cleanup-evidence.md](active/1456-k02-cleanup-evidence.md) |
| SPEC-1457 | active | [1457-k04-when-cleanup.md](active/1457-k04-when-cleanup.md) |
| SPEC-1458 | active | [1458-k02-evidence-consumers.md](active/1458-k02-evidence-consumers.md) |
| SPEC-1460 | active | [1460-k02-overlay-restore.md](active/1460-k02-overlay-restore.md) |
| SPEC-1461 | active | [1461-k02-diverging-lexical.md](active/1461-k02-diverging-lexical.md) |
| SPEC-1462 | active | [1462-k02-diverging-pure.md](active/1462-k02-diverging-pure.md) |
| SPEC-1464 | active | [1464-k02-source-coverage.md](active/1464-k02-source-coverage.md) |
| SPEC-1465 | active | [1465-k02-fixture-assembly.md](active/1465-k02-fixture-assembly.md) |
| SPEC-1466 | active | [1466-k02-paired-reports.md](active/1466-k02-paired-reports.md) |
| SPEC-1467 | active | [1467-k02-rejection-review.md](active/1467-k02-rejection-review.md) |
| SPEC-1468 | active | [1468-k02-project-build-boundary.md](active/1468-k02-project-build-boundary.md) |
| SPEC-1469 | active | [1469-k02-window-lineage.md](active/1469-k02-window-lineage.md) |
| SPEC-1470 | active | [1470-k03-second-call-conflict.md](active/1470-k03-second-call-conflict.md) |
| SPEC-1471 | active | [1471-k04-when-static-drops.md](active/1471-k04-when-static-drops.md) |
| SPEC-1472 | active | [1472-k02-cleanup-symbols.md](active/1472-k02-cleanup-symbols.md) |
| SPEC-1474 | active | [1474-k02-cleanup-declarations.md](active/1474-k02-cleanup-declarations.md) |
| SPEC-1475 | active | [1475-k02-move-parameter-label.md](active/1475-k02-move-parameter-label.md) |
| SPEC-1476 | active | [1476-k02-replay-identity.md](active/1476-k02-replay-identity.md) |
| SPEC-1477 | active | [1477-k02-generated-move-oracle.md](active/1477-k02-generated-move-oracle.md) |
| SPEC-1479 | active | [1479-k02-review-preflight.md](active/1479-k02-review-preflight.md) |
| SPEC-1480 | active | [1480-k02-offline-diagnostic-candidate.md](active/1480-k02-offline-diagnostic-candidate.md) |
| SPEC-1481 | active | [1481-k02-named-diagnostic-replay.md](active/1481-k02-named-diagnostic-replay.md) |
| SPEC-1482 | active | [1482-k02-whole-transfer-diagnostics.md](active/1482-k02-whole-transfer-diagnostics.md) |
| SPEC-1483 | active | [1483-k02-binding-recovery.md](active/1483-k02-binding-recovery.md) |
| SPEC-1484 | active | [1484-k02-immediate-releases.md](active/1484-k02-immediate-releases.md) |
| SPEC-1485 | active | [1485-k02-diagnostic-order.md](active/1485-k02-diagnostic-order.md) |
| SPEC-1486 | active | [1486-k02-fuzz-coverage.md](active/1486-k02-fuzz-coverage.md) |
| SPEC-1487 | active | [1487-k02-analysis-identity.md](active/1487-k02-analysis-identity.md) |
| SPEC-1488 | active | [1488-k02-selected-targets.md](active/1488-k02-selected-targets.md) |
| SPEC-1491 | active | [1491-cursor-direct-borrow-call-rebind.md](active/1491-cursor-direct-borrow-call-rebind.md) |
| SPEC-1492 | active | [1492-cb-retained-map-refine.md](active/1492-cb-retained-map-refine.md) |
| SPEC-1493 | active | [1493-plain-lexical-borrow-before-cursor.md](active/1493-plain-lexical-borrow-before-cursor.md) |
| SPEC-0292 | drafts/v0.43 | [0292-immediate-consuming-sequence.md](drafts/v0.43/0292-immediate-consuming-sequence.md) |
| SPEC-0334 | drafts/v0.44 | [0334-nullable-string-map-abi.md](drafts/v0.44/0334-nullable-string-map-abi.md) |
| SPEC-0335 | drafts/v0.44 | [0335-map-borrow-caller-proof.md](drafts/v0.44/0335-map-borrow-caller-proof.md) |
| SPEC-0336 | drafts/v0.44 | [0336-single-map-callable-results.md](drafts/v0.44/0336-single-map-callable-results.md) |
| SPEC-0337 | drafts/v0.44 | [0337-single-map-conditional-owner.md](drafts/v0.44/0337-single-map-conditional-owner.md) |
| SPEC-0338 | drafts/v0.44 | [0338-never-condition-evaluation.md](drafts/v0.44/0338-never-condition-evaluation.md) |
| SPEC-0339 | drafts/v0.44 | [0339-unit-call-argument-values.md](drafts/v0.44/0339-unit-call-argument-values.md) |
| SPEC-0340 | drafts/v0.44 | [0340-nullable-nominal-retest-view.md](drafts/v0.44/0340-nullable-nominal-retest-view.md) |
| SPEC-1595 | drafts/v0.107 | [1595-io-s3-file-metadata-and-directories.md](drafts/v0.107/1595-io-s3-file-metadata-and-directories.md) |
| 已完成 Spec（1316 份） | archive | [archive/specs/README.md](../archive/specs/README.md) |

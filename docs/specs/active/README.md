# Active Specs

> **性质**：当前变更索引 · **状态**：current · **读取时机**：查找已批准或实施中的 Goal 时 · **唯一真源**：本目录 Spec

当前保留 53 份活跃 Spec。新增与归档同步登记到[冻结库存](../inventory.md)。

- [SPEC-0341: D10 统一 compilation-unit 检查与代码生成管线](0341-shared-lowering-core.md)
- [SPEC-1043：单个 Int 快照闭包的同步一跳移交](1043-scoped-owned-int-snapshot-relay.md)。
- [SPEC-1335：E5 第三轮分层复审](1335-e5-third-layered-review.md)。
- [SPEC-1336：`View` 的 Copyable 下标读取](1336-view-copyable-index.md)。
- [SPEC-1337：并发输出与顺序](1337-concurrent-output.md)。
- [SPEC-1338：文件私有名称与枚举 `when`](1338-file-private-names-enum-when.md)。
- [SPEC-1339：有符号整数 `MIN_VALUE.checkedRem(-1)` 与 `%` 溢出语义对齐](1339-signed-min-rem-overflow.md)。
- [SPEC-1340：无主体 `when` 条件分支与续流智能窄化](1340-subjectless-when-narrowing.md)。
- [SPEC-1341：非 `Equatable` 枚举在 `when` 中允许单元 case 值条件](1341-non-equatable-enum-unit-case-when.md)。
- [SPEC-1408：C1 可空资源局部条件消费至词法清理](1408-c1-nullable-lexical-resource.md)。
- [SPEC-1446：CF-01 外层普通 guard 的互补资源退出](1446-cf-guarded-complementary-resource.md)。
- [SPEC-1447：LP-01 两个不变外层 owner 与 fresh carrier 的裸 Return](1447-lp01-two-invariant-outer-return.md)。
- [SPEC-1448：CB-01/CB-02 预绑定选择回调的重复 Map 同步调用](1448-cb-retained-map-choice.md)。
- [SPEC-1449：LP-01 两个不变外层 owner 与 fresh carrier 的裸 Break](1449-lp01-two-invariant-outer-break.md)。
- [SPEC-1450：LP-01 两个不变外层 owner 的 common-tail Borrow 与 guarded Continue](1450-lp01-two-invariant-outer-common-borrow.md)。
- [SPEC-1451：Held 循环内两个独立 Shared print 的反序短借用](1451-held-loop-reversed-shared-prints.md)。
- [SPEC-1452：K02 整根转移与实例归属](1452-k02-resource-relocation.md)。
- [SPEC-1453：K02 整根转移后的拒绝与回退](1453-k02-relocation-rejection.md)。
- [SPEC-1454：K02 只读对照核验历史移动标签角色](1454-k02-prior-label-role.md)。
- [SPEC-1455：K03 连续独占调用与倒序具名实参](1455-k03-named-inout.md)。
- [SPEC-1456：K02 分开报告清理核对和未发布清理](1456-k02-cleanup-evidence.md)。
- [SPEC-1457：K04 when 路径的投影与原生析构](1457-k04-when-cleanup.md)。
- [SPEC-1458：K02 双入口和随机差分核对清理证据](1458-k02-evidence-consumers.md)。
- [SPEC-1460：K02 跨文件声明变更与覆盖撤回](1460-k02-overlay-restore.md)。
- [SPEC-1461：K02 发散调用的词法清理边界](1461-k02-diverging-lexical.md)。
- [SPEC-1462：K02 发散前的纯内存值释放](1462-k02-diverging-pure.md)。
- [SPEC-1464：K02 逐文件核对缺报和未比较状态](1464-k02-source-coverage.md)。
- [SPEC-1465：K02 单文件排除与完整项目装配](1465-k02-fixture-assembly.md)。
- [SPEC-1466：K02 同进程核对影子报告的覆盖范围](1466-k02-paired-reports.md)。
- [SPEC-1467：K02 原拒绝单元诊断复核与整体回退](1467-k02-rejection-review.md)。
- [SPEC-1468：K02 跨文件项目与构建入口回退](1468-k02-project-build-boundary.md)。
- [SPEC-1469：K02 工时评审窗口的历史连续性](1469-k02-window-lineage.md)。
- [SPEC-1470：K03 第二次调用的同根冲突归属](1470-k03-second-call-conflict.md)。
- [SPEC-1471：K04 选择分支的静态清理归属](1471-k04-when-static-drops.md)。
- [SPEC-1472：K02 单块清理的槽位与符号完整性](1472-k02-cleanup-symbols.md)。
- [SPEC-1474：K02 单块清理与同轮声明归属](1474-k02-cleanup-declarations.md)。
- [SPEC-1475：K02 直线整值移出诊断的实参与形参归属](1475-k02-move-parameter-label.md)。
- [SPEC-1476：K02 独立回放凭据与原函数绑定](1476-k02-replay-identity.md)。
- [SPEC-1477：K02 生成样本逐次移出与正式诊断核销](1477-k02-generated-move-oracle.md)。
- [SPEC-1479：K02 接管评审的收益与独立回放联合核对](1479-k02-review-preflight.md)。
- [SPEC-1480：K02 离线独立构造整单元移出诊断](1480-k02-offline-diagnostic-candidate.md)。
- [SPEC-1481：K02 双文件具名交付的离线诊断与双入口核对](1481-k02-named-diagnostic-replay.md)。
- [SPEC-1482：K02 直线整根转移与失败写入诊断候选](1482-k02-whole-transfer-diagnostics.md)。
- [SPEC-1483：K02 局部声明失败后的多诊断恢复](1483-k02-binding-recovery.md)。
- [SPEC-1484：K02 同槽纯移动值的释放计数](1484-k02-immediate-releases.md)。
- [SPEC-1485：K02 多错求值顺序与来源角色](1485-k02-diagnostic-order.md)。
- [SPEC-1486：K02 随机差分的目标函数覆盖](1486-k02-fuzz-coverage.md)。
- [SPEC-1487：K02 只读对照的产物来源核验](1487-k02-analysis-identity.md)。
- [SPEC-1488：K02 同签名调用的声明与实参归属](1488-k02-selected-targets.md)。
- [SPEC-1491：只读游标的有界直接借用调用换绑](1491-cursor-direct-borrow-call-rebind.md)。
- [SPEC-1492：CB-01/CB-02 预绑定 Map 回调的有界 Refine 消费](1492-cb-retained-map-refine.md)。
- [SPEC-1493：BR-X02 同根普通词法派生借用后接只读游标](1493-plain-lexical-borrow-before-cursor.md)。
- [SPEC-1590：`koven.math` 的任意精度数值](1590-koven-math-big-numbers.md)。

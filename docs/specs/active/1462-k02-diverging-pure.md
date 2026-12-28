# SPEC-1462：K02 发散前的纯内存值释放

> **性质**：实施合同 · **状态**：in-progress · **读取时机**：验证本项接管前置条件时 · **唯一真源**：本项范围与验收记录

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-P3-1462` |
| 所属 Phase | Phase 3 |
| 语言规范 | [Guide v0.103](../../guide/README.md)，无语义变化 |
| 批准依据 | 用户批准持续并行推进 V2 接管，主干基点 `45004efc1`，复用已核对的 `00f0701f7` |
| 前置 Spec | [SPEC-1461](1461-k02-diverging-lexical.md) |
| 关联 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |

## 目标与边界

核对调用前能提前释放的纯内存值，区分最后一次调用仍持有、已消费和无关的根。仅验证候选，不改变生产检查、Refine 和诊断权限。

## 验收

- [x] 核对局部、形参、混合资源、分支汇合、发散后的不可达使用及借用实参，禁止为未返回的调用补清理。
- [ ] 核对合并候选的适用 CI 及独立门禁。

## 依据与限度

[纯内存值的 ASAP 规则](../../guide/10-ownership-borrowing-drop.md)允许在无后续依赖时提前释放。
[对照实现](../../../crates/lang-frontend/src/ownership_checking/kernel_projection/shadow/k02/divergence.rs)仅对已有发散出口的投影
检查具名集合。当前调用和外层尚未完成的调用沿用内核操作数及形参模式，区分按值复制、共享与独占。
直接发散的分支没有正常退出点。更早的可用证据按槽记录最后操作，从后续移出、写入和持有反向排除前驱。
已关闭的借用、重新赋值和正常汇合与发散后的模拟离域分开处理。

## 定向验证

原对照遗漏发散前已经结束的纯内存根。第一轮修正仍把另一条路径要交付的根计为已释放，
[通道样例](../../../scripts/tests/fixtures/t1_acceptance/drain_cloned_senders.ko)的 `fill` 可复现。
复核还发现外层未完成实参、复制字段、不可达的第二次发散、局部借用和字段写入五类反例。
分别补入[合同测试](../../../crates/lang-frontend/tests/ownership_k02_shadow_contract.rs)，保留最后一次读取及仍然借用的对照组。

`cargo test --locked --offline -p lang-frontend --test ownership_k02_shadow_contract` 15 项通过。
与 SPEC-1461 共增加五项，逐函数断言 47 组结果。对应 Clippy、格式和差异检查通过。
重新构建 kovenc 后，以 `git grep -lE '(^|[;{}])[[:space:]]*(error|exitProcess)\('` 选择
非标准库的受跟踪 .ko 文件，复用 K02 扫描器核对 89 份输入。报告共 587 个函数，其中 374 个完成清理对照，
213 个无跟踪槽，分歧 0。另有 1 份文件报告未比较，1 份无报告，均未计作成功对照。
多块对照不证明动态执行次数或具体时刻。未改变生产清理、内核输入图或正式诊断。

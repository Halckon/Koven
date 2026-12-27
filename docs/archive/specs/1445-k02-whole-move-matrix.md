# SPEC-1445：K02 同型资源整值操作的有界验证

> **性质**：实施合同 · **状态**：done · **读取时机**：验证本项接管前置条件时 · **唯一真源**：本项范围与验收记录

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | `KOV-P3-1445` |
| 所属 Phase | Phase 3 |
| 语言规范 | [Guide v0.103](../../guide/README.md)，无语义变化 |
| 批准依据 | 2026-12-27 用户要求持续并行推进 V2 接管计划，基点 `6669b4dde` |
| 前置 Spec | [SPEC-1417](../../archive/specs/1417-k02-independent-equivalence.md) |
| 关联 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |

## 目标与边界

两个可变同型根，三次操作各选四种整值移出或重新赋值之一。离线逐例比对，原生合并运行。仅验证候选，不改变生产检查、Refine 和诊断权限。

## 验收

- [x] 64 份序列均不重复。准确核对接受与拒绝的分母、成功交付及清理、错误位置与来源。仅一次原生构建核对全部可运行函数的实例释放次序。
- [x] [#1000 验收](https://github.com/Halckon/Koven/actions/runs/52119172824) `36b8207cb` 的两端定向测试、Clippy、Linux Preview、F5 与 Kernel 通过。macOS Preview 未取得执行机，消费跳过，汇总未通过。用户明确豁免该项后合入 `45004efc1`，不作双宿主发行证据。

## 输入与边界

[共享生成器](../../../scripts/loan_kernel/phase2_replay/tests/k02_cases/sequence.rs)按三个独立的四选一操作编号，
初始 a、b 的实例标识为 1、2。每次重建赋予新的构造编号，旧值交付或被覆盖时必须先释放，
函数出口再逆序释放仍然存活的值。析构直接打印字符串标识，避免把插值产生的临时清理混进样本。

[离线验证](../../../scripts/loan_kernel/phase2_replay/tests/k02_cases/matrix.rs)逐个建立原单元，
复用 B04 调用身份、K02 独立推演与正式产物对照。拒绝单元不生成可执行的清理计划。
[原生验证](../../../crates/lang-cli/tests/ownership_shadow_cli/k02_matrix.rs)只合并可运行的函数，
一次构建运行，逐个核对函数边界和实例编号。交换首组前两个实例会使输出比较失败。
`take` 为空函数，原生观察提供析构顺序，交付身份由离线轨迹与正式交付表核对。
该矩阵不改变原准入清单。

## 验收记录

按操作序列去重，共 64 份。46 份接受，调用方有 52 次交付、126 次覆盖或出口清理。
内核轨迹中 178 个实例标识与原生预期逐项一致，原生实际输出也逐项匹配。
16 份单错、2 份双错共 20 条 L0131，均核对主位置、此前成功移出与形参。
交换两个同型实例的预期编号后，离线与原生验证分别发现顺序错误。

定向运行 `k02_eligibility unit_review::matrix`、`ownership_shadow_cli k02_matrix::` 各 1 项通过。
对应 Clippy 和 rustfmt 通过，其他已验项目未重复执行。

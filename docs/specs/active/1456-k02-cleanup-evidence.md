# SPEC-1456：K02 分开报告清理核对和未发布清理

> **性质**：实施合同 · **状态**：in-progress · **读取时机**：验证本项接管前置条件时 · **唯一真源**：本项范围与验收记录

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-P3-1456` |
| 所属 Phase | Phase 3 |
| 语言规范 | [Guide v0.103](../../guide/README.md)，无语义变化 |
| 批准依据 | 用户批准持续并行推进 V2 接管，主干基点 `45004efc1`，复用 #1002 的 `0fa7db1ce` |
| 前置 Spec | [SPEC-1417](../../archive/specs/1417-k02-independent-equivalence.md) |
| 关联 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |

## 目标与边界

沿用 K02Outcome 分类，修正仅在 K02 影子开关下输出的函数计数，扫描汇总保留证据差别。仅验证候选，不改变生产检查、Refine 和诊断权限。

## 验收

- [x] 已核对的清理和未核对完整清理的接受项分列。拒绝、延后与未比较均不虚增清理，关闭开关的退出码和正式输出不变。
- [ ] 核对合并候选的适用 CI 及独立门禁。

## 定向验证

[CLI 进程测试](../../../crates/lang-cli/tests/ownership_k02_shadow_cli.rs)验证 `KOVEN_OWNERSHIP_SHADOW_K02=1`
只增加 stderr 影子行。正式输出与退出码保持不变。两项通过，`cargo build --locked --offline -p lang-cli`
与两个受影响 CLI 集成目标的 Clippy 通过。内部影子报告新增必填项 `without_unit_drops`，
[扫描器](../../../scripts/check_ownership_k02_shadow.py)不从旧格式反推是否发布。延后期间仍可能保留部分事实，该计数只表示未核对完整清理。

独立复核用三种相矛盾的进程结果复现计数误收。扫描器现在在汇总前核对退出码与证据，
拒绝退出 1 却报告已核对清理、退出 0 却报告拒绝，以及明确延后错误附带清理一致的情况。
保留其它操作错误的既有记录，退出 0 也可有未核对清理的接受项。

从 [K04 原件](../../../scripts/loan_kernel/phase2_replay/tests/k04_cases/branch.ko)移除重建语句，保留消耗与汇合。
原检查退出 2 却报告 `agree_cleanup=2`。修正后开关两次均保留延后错误和空 stdout，
`agree_cleanup=0`、`without_unit_drops=2`、`out_of_scope=1`。该输入不具备原生验收条件。

用原件、SPEC-1453 两槽移空后赋值再消费两槽的拒绝样例、上述未重建变体混跑扫描器。
三份输入八个函数，核对拒绝 1、清理 2、未核对完整清理 3、范围外 2。
只有未重建变体记录退出 2，无扫描分歧。

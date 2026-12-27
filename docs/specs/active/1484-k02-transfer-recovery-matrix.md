# SPEC-1484：K02 新绑定与已有目标恢复的进程差分

> **性质**：实施合同 · **状态**：in-progress · **读取时机**：验证本项接管前置条件时 · **唯一真源**：本项范围与验收记录

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-P3-1484` |
| 所属 Phase | Phase 3 |
| 语言规范 | [Guide v0.103](../../guide/README.md)，无语义变化 |
| 批准依据 | 用户批准持续并行推进 V2 接管，主干基点 `45004efc1`，复用已推送的 `b225d6c0e` |
| 前置 Spec | [SPEC-1417](../../archive/specs/1417-k02-independent-equivalence.md) |
| 关联 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |

## 目标与边界

复用现有生成器的移出历史、诊断坐标与进程检查，对照新建绑定与已有变量在整根转移失败后的后续读取、消费和重新赋值。仅验证候选，不改变生产检查、Refine 和诊断权限。

## 验收

- [x] 区分失败绑定与已有目标的恢复，交叉两类资源和两种作用域，核对后续错误的来源、形参和顺序，包含正常接受对照。默认种子与每份样本一次进程调用不变。
- [ ] 核对合并候选的适用 CI 及独立门禁。

## 定向验证

[原随机生成器](../../../scripts/ownership_k02_shadow_fuzz.py)只重复访问六个外层根。
在原有移出历史上增加成功转移的目标重建，复用真实进程和失败留样。
固定组合包括 Handle 和 Pure、函数顶层和内层块、可用或已移出的来源、
新绑定或已有活值或已有空槽、是否再次消费和追读来源。最后均用备用值重建再消费。

- `python3 -B scripts/ownership_k02_shadow_fuzz.py --transfers --jobs 3` 在 SPEC-1483 构建的
  kovenc 上检查 48 个不同程序，12 个接受、36 个拒绝。共核对 88 条 L0131，
  其中 24 条来自转移，64 条来自调用。清理核对 60 个函数，另有 144 个函数缺完整清理表，
  48 个空 main 按原合同排除。零分歧、零缺报。每个程序调用一次编译器。
- 另将这 48 份源码按生成顺序从第二份开始、第一份收尾，作为同一 URI 的连续版本送入已有 lang-lsp。
  复用[入口脚本](../../../scripts/check_ownership_k02_entries.py)的发布边界与 UTF-16 坐标换算。
  48 轮、88 条诊断与独立预期逐条相符，末轮清空。此项为一次性旧路径对照，未切换 LSP。
- `python3 -B -m unittest scripts.tests.test_ownership_k02_shadow_fuzz scripts.tests.test_check_ownership_k02_entries`
  23 项通过。新增两项在原版本缺生成入口时失败。按序将 0 至 1999 各种子的源码与预期诊断
  用键排序的紧凑 JSON 编码拼接，改动前后 SHA-256 前缀均为 `fb726493e6c8`，未重复编译这些种子。
  组合参数与随机参数同传时退出 2。未执行本地全量测试或改变正式准入条件。

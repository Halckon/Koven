# SPEC-1481：K02 双文件具名交付的离线诊断与双入口核对

> **性质**：实施合同 · **状态**：in-progress · **读取时机**：验证本项接管前置条件时 · **唯一真源**：本项范围与验收记录

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-P3-1481` |
| 所属 Phase | Phase 3 |
| 语言规范 | [Guide v0.103](../../guide/README.md)，无语义变化 |
| 批准依据 | 用户批准持续并行推进 V2 接管，主干基点 `45004efc1`，复用已推送的 `d711c0aa3` |
| 前置 Spec | [SPEC-1417](../../archive/specs/1417-k02-independent-equivalence.md) |
| 关联 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |

## 目标与边界

复用 CLI 与 LSP 倒序具名项目的源码，独立构造同一调用多条移出错误的候选，核对不同实参及当前选中的跨文件形参。仅验证候选，不改变生产检查、Refine 和诊断权限。

## 验收

- [x] 验证同一调用的多条有序诊断、实参换位、另一文件声明位移和撤回。拒绝错序与错挂。不得改变生产检查或扩大正式白名单。
- [ ] 核对合并候选的适用 CI 及独立门禁。

## 定向验证

[离线候选](../../../scripts/loan_kernel/phase2_replay/tests/k02_cases/candidate.rs)复用 SPEC-1480 的整份拒绝与诊断对象对照。
原候选在位置实参与倒序具名实参两例都因要求单实参而失败。现按语句、实参字节起点检查顺序，
逐个核对直接消费的整根名称，按本轮定型调用选取形参。反例另证实后一次失败原可误指向前一次失败，
现拒绝以此前失败的读取作为移出来源。拒绝错序、重复、操作数交换和形参错挂。

独立审查补充两项故障注入。调用前已移出的值不能把本次首个失败实参当成移出点。
同型槽整体替换且保留所有源码坐标时，诊断对象本身无法发现错绑。现按首次建槽核对名称声明，
覆盖形参、直接初始化和整根转移。两项在修复前均能复现，未发现正常投影产生这些输入。
复审发现转移右值带括号时可误拒。用 `val x = ((source))` 复现后，复用离线调用图已有的
分组剥离逻辑，按内部名称区间核对转移。

[双文件回放](../../../scripts/loan_kernel/phase2_replay/tests/k02_cases/multifile.rs)与
[双入口脚本](../../../scripts/check_ownership_k02_entries.py)共享调用及声明片段。
提取前后逐字节核对初始项目与七轮编辑。离线覆盖其中五种连续源码状态，另外两轮仅改变打开或关闭状态。

- `cargo test --offline --locked --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml --test k02_eligibility`
  42 项通过，对应 Clippy 通过。
- `python3 -B -m unittest scripts.tests.test_check_ownership_k02_entries` 12 项通过。
  复用已有 kovenc 与 lang-lsp，定向执行具名项目的 CLI 开关与 LSP 对照，七轮诊断数为 `2/2/2/2/2/0/0`。
  两个入口均未接入离线候选。未运行本地全量测试。

# SPEC-1485：K03 单块直接调用的借用冲突标签核对

> **性质**：实施合同 · **状态**：in-progress · **读取时机**：验证本项接管前置条件时 · **唯一真源**：本项范围与验收记录

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-P3-1485` |
| 所属 Phase | Phase 3 |
| 语言规范 | [Guide v0.103](../../guide/README.md)，无语义变化 |
| 批准依据 | 用户批准持续并行推进 V2 接管，主干基点 `45004efc1`，复用已提交的 `1bb062639` |
| 前置 Spec | [SPEC-1411](../../archive/specs/1411-k03-consecutive-inout.md) |
| 关联 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |

## 目标与边界

在现有只读影子入口按定型实参映射核对同一次直接调用的整根借用冲突，区分历史移动的名称位置与独占冲突的标记位置。仅验证候选，不改变生产检查、Refine 和诊断权限。

## 验收

- [x] 正序和倒序具名调用中的冲突来源、形参、角色和声明文件均须正确。变异可在不改诊断码和主区间时被检出，保持旧的多块和生产路径。
- [ ] 核对合并候选的适用 CI 及独立门禁。

## 定向验证

[双文件测试](../../../crates/lang-frontend/src/ownership_checking/kernel_projection/shadow/k02/parameter_tests.rs)
复用 L0131 的同轮分析与影子比较。一次正常调用后，正序和倒序具名调用各产生一条 L0135。
原区间检查在换错形参后仍报告两条一致。现先按本轮已选调用和定型映射确认实参归属，
再按角色比对同源的冲突起点和跨文件形参。角色仍依赖当前前端标签文案。

独立审查发现共享名称加括号后，原查找会漏掉主位置或来源位置。
用 `inspect(&left, ((left)))` 和 `inspect(other = (right), target = &right)` 复现。
投影和对照共用透明分组剥离逻辑，识别内层名称时保留外层冲突区间。
两种拼写、两种实参顺序各注入八组错误，包括另一形参、同坐标异文件、缺失、重复、错误角色、
换序和借用前次调用的区间。复审确认以上 32 项变异可识别。保持原入口的多块、间接调用和外部借用边界。

- `cargo test --offline --locked -p lang-frontend --lib ownership_checking::kernel_projection::shadow::`
  28 项与 `--test ownership_k02_shadow_contract` 15 项通过。前端库 Clippy 通过。
- 以 SPEC-1483 的 kovenc 为基线，在裸名称修复后对照 `scripts/loan_kernel/differential_cases` 下
  三份 `exclusive-call-*`、两份 `move-*-shared-call`、`projected-reborrow-shared-parent`、
  `shared-parent-reborrow`、`receiver-reservation-live-shared`，另测上述两次冲突的单文件输入。
  分组修复后重新构建，另验括号变体。双影子开启时每组新旧输出、退出码均一致，没有分歧或漏报。
  未修改正式检查器、借用结束动作或运行本地全量测试。

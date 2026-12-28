# SPEC-1461：K02 发散调用的词法清理边界

> **性质**：实施合同 · **状态**：in-progress · **读取时机**：验证本项接管前置条件时 · **唯一真源**：本项范围与验收记录

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-P3-1461` |
| 所属 Phase | Phase 3 |
| 语言规范 | [Guide v0.103](../../guide/README.md)，无语义变化 |
| 批准依据 | 用户批准持续并行推进 V2 接管，主干基点 `45004efc1`，复用已核对的 `00f0701f7` |
| 前置 Spec | [SPEC-1417](../../archive/specs/1417-k02-independent-equivalence.md) |
| 关联 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |

## 目标与边界

识别语句级 Nothing 调用之后为闭合投影图补入的离域动作，保留调用之前已执行的清理。仅验证候选，不改变生产检查、Refine 和诊断权限。

## 验收

- [x] 核对嵌套资源、已结束作用域、先覆盖再发散以及存在正常出口的分支。保留原内核图和判定。
- [ ] 核对合并候选的适用 CI 及独立门禁。

## 定向验证

[控制流投影](../../../crates/lang-frontend/src/ownership_checking/kernel_projection/control.rs)
为语句级不返回调用保留闭合图所附加的操作数目，入口插入代理初始化不会改变这个相对位置。
[影子对照](../../../crates/lang-frontend/src/ownership_checking/kernel_projection/shadow/k02.rs)
忽略模拟离域产生的词法动作，同时保留先前已正常离域的动作、覆盖和其他臂的正常出口。

原实现给嵌套作用域多计一次词法清理。新增 `k02_diverging_call_lexical_cleanup` 先复现，
再核对六种函数的具名清理结果。没有执行会发散的程序。

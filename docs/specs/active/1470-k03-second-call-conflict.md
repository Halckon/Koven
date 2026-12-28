# SPEC-1470：K03 第二次调用的同根冲突归属

> **性质**：实施合同 · **状态**：in-progress · **读取时机**：验证本项接管前置条件时 · **唯一真源**：本项范围与验收记录

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-P3-1470` |
| 所属 Phase | Phase 3 |
| 语言规范 | [Guide v0.103](../../guide/README.md)，无语义变化 |
| 批准依据 | 用户批准持续并行推进 V2 接管，主干基点 `45004efc1`，复用已推送的 `08e41d36c` |
| 前置 Spec | [SPEC-1411](../../archive/specs/1411-k03-consecutive-inout.md) |
| 关联 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |

## 目标与边界

沿用连续调用样本，在第二次调用引入同根冲突，按实参书写顺序独立核对角色和冲突归属。仅验证候选，不改变生产检查、Refine 和诊断权限。

## 验收

- [x] 核对两种实参次序、根选择、同一调用内的冲突起点和所选形参。错用前一次调用的位置或换错形参须被检出。
- [ ] 核对合并候选的适用 CI 及独立门禁。

## 定向验证

[连续调用回放](../../../scripts/loan_kernel/phase2_replay/tests/k03_consecutive_inout_contract.rs)先用原输入验证不同根不会产生同根证据。
随后只让第二次调用的共享和独占实参指向同一个根。位置实参与倒序具名实参各测左右两个根。
B05 参考轨迹、内核 `LOAN_CONFLICT` 和前端 L0135 的主位置与冲突起点一致，所选形参按本次实参角色确定。
每组在原分析上分别错挂前次主位置、前次起点或另一形参，12 次错误比较均被识别。
复审后共用 [K02 拒绝单元检查](../../../scripts/loan_kernel/phase2_replay/tests/host/rejected.rs)，
要求验证失败并返回同轮原分析，清理表、借用及执行事实均未发布。K02 与 K03 受影响的 35 项复跑通过。

运行 `cargo test --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml --offline --locked --test k03_consecutive_inout_contract`，
四项及对应 Clippy、格式检查通过。正常输入和原生程序文本不变。拒绝输入未做原生执行，
不据此推断正常路径已发布独占结束动作。

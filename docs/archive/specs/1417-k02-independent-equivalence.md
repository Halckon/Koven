# SPEC-1417：K02 直线操作独立等价验证

> **性质**：实施合同 · **状态**：done · **读取时机**：核对本项范围和验收时 · **唯一真源**：本项交付与验收记录

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | `KOV-P3-1417` |
| 所属 Phase | Phase 3 前端离线回放 |
| 语言规范 | [Guide v0.100](../../guide/README.md)，无语言语义变化 |
| 批准依据 | 2026-12-26 用户确认 K02 独立等价验证、P03、P04 和 G01，首批合流基点 `5ee6e43b6` |
| 前置 Spec | [SPEC-1410](1410-k02-eligibility.md) |
| 关联 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |

## 目标与边界

对固定的七个函数记录，逐个区分接管证据完整、可验证的无清理义务和缺少原单元事实。

[独立对照](../../../scripts/loan_kernel/phase2_replay/tests/k02_cases/equivalence.rs)复用 B04 同轮调用图、A05 诊断对照和 B06 事件校验。按声明、类型和操作求值顺序追踪每次初始化，对照内核与前端。保持五类排除及现有前端权威，不接入 E2/E3/E5。

## 验收

- [x] 逐错核对原顺序、码、完整区间、首次移出与形参角色。按实例核对覆盖、交付和唯一释放。交换来源、同型目标替换、删去一轮完整生命周期或以隔离结果替代原单元时均须被检出。
- [x] [PR #994 实现候选](https://github.com/Halckon/Koven/actions/runs/51903510419) `d7258d5a6` 的双宿主 CI、Code CI Evidence v2、Kernel、F5 和 F6 通过。

## 本地验证

`cargo test --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml --locked --offline --test k02_eligibility` 10 项通过，包含既有 3 项。定向 Clippy 通过。四条接受和两条拒绝记录证据完整，三次 L0131 顺序及位置一致。`rejected.ko` 中的 `take` 缺 UnitDrops，隔离后一次析构一致仍不能替换原行。**原清单保持不准入。** 未切换生产诊断。

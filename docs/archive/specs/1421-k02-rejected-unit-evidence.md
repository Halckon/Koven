# SPEC-1421：K02 拒绝单元的清理义务与发布边界

> **性质**：实施合同 · **状态**：done · **读取时机**：核对本项范围和验收时 · **唯一真源**：本项交付与验收记录

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | `KOV-P3-1421` |
| 所属 Phase | Phase 3 |
| 语言规范 | [批准时 v0.100](../guides/v0.100/README.md)，[合流时 v0.101](../../guide/README.md)，无语言语义变化 |
| 批准依据 | 2026-12-26 用户确认在 #994 合并后推进 K02 缺失证据、P05 与 Registry，基点 `fd1f24972` |
| 前置 Spec | [SPEC-1417](../../archive/specs/1417-k02-independent-equivalence.md) |
| 关联 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |

## 目标与边界

在原始 rejected.ko 的完整输入中独立核对 take 的清理义务，逐项区分原单元正式发布、离线验证和生产准入。保留三次 L0131、七条必测记录及五类排除。不修改 E2/E3/E5 或生产判定。

## 验收

- [x] 原始声明、形参、释放位置或次数不符须失败。拒绝单元保持无可执行清理产物，隔离编译不能作为原单元事实。
- [x] [PR #996 实现候选](https://github.com/Halckon/Koven/actions/runs/52034351435) `75c9a096f` 通过双宿主 CI、Code CI Evidence v2 和独立门禁。

## 本地验证

| 验收项 | 定向目标 | 实际结果 |
|---|---|---|
| 完整拒绝文件的词法析构 | `cargo test --locked --offline -p lang-frontend --lib ownership_checking::checker::k02_rejected::original_rejected_file_retains_one_lexical_parameter_drop -- --exact` | 1 项通过。历史前端拒绝文件后没有发布析构事实。[测试](../../../crates/lang-frontend/src/ownership_checking/checker/k02_rejected.rs)遍历全部声明，保留三条 L0131，只读运行历史规划器，核对唯一的参数实例、无条件析构事实和清理动作。 |
| K02 投影、诊断和失败发布规则 | `cargo test --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml --locked --offline --test k02_eligibility` | 13 项通过。旧回放在删除析构记录或换入隔离投影后仍通过。现可检出缺失、重复、错误的根、来源或出口，以及截短输入、等长异源投影和基本块区间偏移。七条必测与五类排除未变，正式 Unit 仍按原序报告三条 L0131，验证失败，交付、清理表为空。 |
| 静态检查 | `cargo clippy --locked --offline -p lang-frontend --all-targets -- -D warnings`，离线目标 `k02_eligibility` 同级 Clippy，改动文件 rustfmt 检查 | 通过。 |

[两项检查共用原始输入](../../../scripts/loan_kernel/phase2_replay/tests/k02_cases/rejected_witness.rs)与字节区间。
`rejected.ko` 指纹为 `0xc6cf08734e295a45`，`take` 的形参 `h` 在函数体出口承担一次析构。
历史单文件检查只核对首次移动标签，正式 Unit 另核对选中的形参标签。
补充证据没有生成 `UnitDropFact`，影子结果仍为 `AgreeAcceptedWithoutUnitDrops`，不能据此接管生产判定。

## 主干合流复核

合入 #995 后在 `3e023b3da` 核对三份样本指纹及拒绝文件的声明和错误区间，离线 `k02_eligibility` 严格 Clippy 通过。前端测试由双宿主 `check_core.sh` 覆盖，离线回放见 [Kernel](https://github.com/Halckon/Koven/actions/runs/52034351480)。本项只关闭离线证据，生产准入仍未开放。

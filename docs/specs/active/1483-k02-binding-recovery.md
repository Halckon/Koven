# SPEC-1483：K02 局部声明失败后的多诊断恢复

> **性质**：实施合同 · **状态**：in-progress · **读取时机**：验证本项接管前置条件时 · **唯一真源**：本项范围与验收记录

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-P3-1483` |
| 所属 Phase | Phase 3 |
| 语言规范 | [Guide v0.103](../../guide/README.md)，无语义变化 |
| 批准依据 | 用户批准持续并行推进 V2 接管，主干基点 `45004efc1`，复用已提交的 `3c8d1fe94` |
| 前置 Spec | [SPEC-1417](../../archive/specs/1417-k02-independent-equivalence.md) |
| 关联 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |

## 目标与边界

单块局部绑定因读取已移出值而失败时，影子多诊断应与原检查器一样继续检查新名字，不能派生首次读取空槽的额外诊断。通用转移、赋值、首错、清理和多块边界不变。仅验证候选，不改变生产检查、Refine 和诊断权限。

## 验收

- [x] 真实读取失败绑定的两条诊断与后续再消费的位置对齐。核对通用空槽保留、失败赋值、连续绑定和重新移出，不把恢复状态交给清理或准入。
- [ ] 核对合并候选的适用 CI 及独立门禁。

## 判定边界

[通用转移](../../../crates/lang-frontend-kernel/src/ownership.rs)失败时目标保留空槽。
[前端投影](../../../crates/lang-frontend/src/ownership_checking/kernel_projection/mod.rs)只有局部声明创建
`Transfer`，已有目标的赋值使用 `ReplaceFrom`。只有保证每次转移都初始化新局部的宿主，才可选择
[单块绑定恢复](../../../crates/lang-frontend-kernel/src/ownership/linear.rs)。窄入口和宽入口分别沿用原输入检查。
首次错误仍在来源。新名字后续可消费一次，再消费时标签指向新名字自己的首次移出。
恢复只生成诊断，不能发布清理。多块、闭包或返回来源错误的复合投影、原有首错与通用多错查询不变。

## 定向验证

[矩阵](../../../scripts/loan_kernel/phase2_replay/tests/k02_cases/matrix.rs)在 `take(a)` 之后用已移出的
`a` 初始化 `tmp`，最后再读 `a`。旧版真实进程和离线回放都复现了首次消费 `tmp` 多报一条。
用 `cargo build --offline --locked -p lang-cli --bin kovenc` 重建。对照已有工具和新工具
（SHA-256 前缀分别为 `caf558c00acf52` 与 `4dc09cd223be86`），三组输入分别关闭和同时开启两套影子。
正式 JSON、退出码一致，通用影子均无分歧。

| 中间操作 | 原 K02 条数 | 正式条数 | 新 K02 条数 |
|---|---:|---:|---:|
| 首次消费 tmp | 3 | 2 | 2 |
| 连续消费 tmp 两次 | 4 | 3 | 3 |
| 转移给 next，消费 next，再消费 tmp | 5 | 3 | 3 |

复用 SPEC-1474 的 22 份源码，双影子模式下新旧工具的退出码和完整输出相同。
独立审查发现只改一个新槽会提前触发重复初始化。改为对调两槽，先核对两种入口均保留原拒绝序列，
再断言候选因声明身份不同而拒绝。复审确认不再因图无效而误通过。

- `cargo test --offline --locked -p lang-frontend-kernel --lib transfer` 8 项通过，保留原空槽与合流测试。
- 离线 `phase2_replay` 的 `k02_eligibility` 44 项与 `a05_multi_diagnostic_order_and_labels_contract` 3 项通过。
  修正故障注入后重跑 `matrix::failed_` 三项通过。
- 前端影子模块 27 项、`ownership_k02_shadow_contract` 15 项通过，内核和前端库、离线目标 Clippy 通过。
  未运行本地全量或形式化证明，未改变接管清单和生产权限。

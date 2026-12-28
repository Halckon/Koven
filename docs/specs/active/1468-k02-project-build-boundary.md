# SPEC-1468：K02 跨文件项目与构建入口回退

> **性质**：实施合同 · **状态**：in-progress · **读取时机**：验证本项接管前置条件时 · **唯一真源**：本项范围与验收记录

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-P3-1468` |
| 所属 Phase | Phase 3 |
| 语言规范 | [Guide v0.103](../../guide/README.md)，无语义变化 |
| 批准依据 | 用户批准持续并行推进 V2 接管，主干基点 `45004efc1`，复用已推送的 `bd24b5901` |
| 前置 Spec | [SPEC-1417](../../archive/specs/1417-k02-independent-equivalence.md) |
| 关联 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |

## 目标与边界

复用原清单和 K04 分支样本，跨文件验证未改动的直线函数也服从整单元准入。仅验证候选，不改变生产检查、Refine 和诊断权限。

## 验收

- [x] 用缺失入口作后继阶段探针，核对 check、build 的影子开关、诊断、输出隔离和修复后恢复。
- [ ] 核对合并候选的适用 CI 及独立门禁。

## 定向验证

[进程回归](../../../crates/lang-cli/tests/ownership_k02_shadow_cli/assembly.rs)固定项目内的
`accepted.ko`，依次装入 K04 原件、重复消费、移除重建、恢复原件。每轮分别启闭影子运行
`check` 和指定不存在入口的 `build`。正式退出码、stdout、去除影子报告后的 stderr 均不变，
未生成输出。每轮七个函数中有一个无跟踪根。

| 输入 | 清理已核对 | 未核对完整清理 | 拒绝一致 | check / build 退出码与原因 |
|---|---:|---:|---:|---|
| 原件与恢复 | 6 | 0 | 0 | 0 / 1，进入入口选择后找不到入口 |
| 重复消费 | 0 | 5 | 1 | 1 / 1，L0131 主位置和两个标签一致 |
| 移除重建 | 0 | 6 | 0 | 2 / 1，均为所有权事实延后 |

`cargo test --offline --locked -p lang-cli --test ownership_k02_shadow_cli` 五项通过。
复审后将未重建样本改为无条件要求延后，单独复跑该项、同目标 Clippy 与格式检查均通过。未链接原生程序。

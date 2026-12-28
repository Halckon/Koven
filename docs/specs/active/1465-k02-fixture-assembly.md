# SPEC-1465：K02 单文件排除与完整项目装配

> **性质**：实施合同 · **状态**：in-progress · **读取时机**：验证本项接管前置条件时 · **唯一真源**：本项范围与验收记录

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-P3-1465` |
| 所属 Phase | Phase 3 |
| 语言规范 | [Guide v0.103](../../guide/README.md)，无语义变化 |
| 批准依据 | 用户批准持续并行推进 V2 接管，主干基点 `45004efc1`，复用已推送的 `165e70fb7` |
| 前置 Spec | [SPEC-1417](../../archive/specs/1417-k02-independent-equivalence.md) |
| 关联 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |

## 目标与边界

复用现有泛型枚举与借用接收者样例，分别核对单文件提前退出与按原依赖装配后的实际覆盖。仅验证候选，不改变生产检查、Refine 和诊断权限。

## 验收

- [x] 保持 fixture 不变，检查两种提前退出原因、装配后的真实报告与开关前后正式输出。无跟踪槽不得计入清理。
- [ ] 核对合并候选的适用 CI 及独立门禁。

## 定向验证

[进程验证](../../../crates/lang-cli/tests/ownership_k02_shadow_cli/assembly.rs)在临时目录复用原始字节，
每种装配均关闭再开启 K02，对比正式诊断、stdout 和退出状态。

- `two_instances.ko` 单文件报告 L0146，无影子报告。按 `test/two-instances.ko` 放置，
  将父目录设为源根后退出 0。误选 test 本身作为源根仍报 L0146。9 个函数逐行核对，均无跟踪槽。
- `borrowed_receiver_caller.ko` 单独使用报告三条 L0080，未执行普通所有权检查。
  以默认包并列装入原始调用方和提供方后，4 个函数中 3 个核对清理，`open` 无跟踪槽。

`cargo test --locked --offline -p lang-cli --test ownership_k02_shadow_cli` 四项及对应 Clippy 通过。
未改样本或重复执行已有的原生行为测试。

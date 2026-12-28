# SPEC-1474：K02 单块清理与同轮声明归属

> **性质**：实施合同 · **状态**：in-progress · **读取时机**：验证本项接管前置条件时 · **唯一真源**：本项范围与验收记录

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-P3-1474` |
| 所属 Phase | Phase 3 |
| 语言规范 | [Guide v0.103](../../guide/README.md)，无语义变化 |
| 批准依据 | 用户批准持续并行推进 V2 接管，主干基点 `45004efc1`，复用已推送的 `c09917fb6` |
| 前置 Spec | [SPEC-1417](../../archive/specs/1417-k02-independent-equivalence.md) |
| 关联 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |

## 目标与边界

核对单块影子中的具名槽与同轮声明，避免同类型、相同释放次数的符号互换后仍被判为一致。仅验证候选，不改变生产检查、Refine 和诊断权限。

## 验收

- [x] 验证直接初始化、整根转移、形参、解构和嵌套块。保留未命名借用代理、正式拒绝和未发布清理的既有边界。
- [ ] 核对合并候选的适用 CI 及独立门禁。

## 定向验证

[故障注入](../../../crates/lang-frontend/src/ownership_checking/kernel_projection/shadow/k02/immediate_tests.rs)保留两个槽、
完整的双向映射和两次释放，只交换符号。原实现仍报告一致。现逐项验证普通局部、整根转移、同型形参、
正序与倒序具名解构，以及两个块中的同名绑定。六组原映射均通过，交换后均报告影子内部故障。

倒序解构曾因按名字书写顺序比对而误报。现沿用 Phase 2 的构造器字段次序。
复审又以混合解构复现错绑。已交付的移动分量不再需要释放，若改挂到同语句中可复制的整数分量，
两侧都会显示零次释放。消费式拆分现在只登记移动专属分量。复测正确映射为零次，错误映射报告故障。
[声明核对](../../../crates/lang-frontend/src/ownership_checking/kernel_projection/shadow/k02/declarations.rs)
只用于接受且可核对清理的单块，不改变正式诊断、拒绝单元或多块判定。

运行 `cargo test --offline --locked -p lang-frontend --lib ownership_checking::kernel_projection::shadow::k02`，
13 项通过。另跑 `--test ownership_k02_shadow_contract`，15 项通过。库及该合同目标的 Clippy 通过。

## 进程对照

以 `cargo build --offline --locked -p lang-cli --bin kovenc` 构建，逐文件用
`kovenc --message-format=json check` 关闭或同时开启两套影子。比较同一份受跟踪源码、正式 JSON、
退出码及原始报告。旧工具文件早于 SPEC-1472，无法确认构建提交。旧、新二进制的 SHA-256 前缀分别为
`687d5c254f9b`、`b601772c4b9a`，本项仅作行为对照。

22 份输入中接受 17、拒绝 5，两轮结果逐文件一致。常规影子 65 个函数一致。
K02 核对清理 47、拒绝 6、未核对完整清理 5、无跟踪槽 7。没有缺报或分歧。
这些计数不说明每个函数都经过单块核对。实际交换故障由单元测试覆盖。未跑全量扫描。

以下各目录内的输入省略 `.ko` 后缀。

- `scripts/loan_kernel/differential_cases` 下的 `move-to-local`、`use-after-move`、`move-after-shared-call`、
  `exclusive-call-distinct-owner`、`cleanup-live-replacement`、`cleanup-destructured-main`、`nested-lexical-exits`。
- `crates/lang-codegen/tests/fixtures` 下的 `multi_borrow/caller_aliases`、`mixed_borrow/same_type_different_roots`、
  `mixed_borrow/resource_payload_named_reverse`、`mixed_borrow/source_live_move`、`mixed_borrow/non_source_inout_writeback`、
  `owned-source-return-0314/owned-results`、`borrow_value_fields/class_capture`。
- `crates/lang-frontend/tests/fixtures/phase3` 下的 `ownership-pass/basic`、`structural-pass/basic`、`closure-fail/basic`。
- `conformance/probes` 下的 `q10_var_reassign_string`、`p18_move_closure`、`z02_neg_move_closure_borrow_capture`。
- `crates/lang-cli/tests/fixtures/ownership-shadow` 下的 `cb03_owned_sync_resource`、`cb03_owned_sync_resource_reuse_rejected`。

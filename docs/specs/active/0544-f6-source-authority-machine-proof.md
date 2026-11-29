# SPEC-0544：F6 第四十四片 `type_checking/source_authority`、`rc` 与 `string` 来源授权与内建所有权模式双轨证明

> **性质**：交付合同 · **状态**：in-progress · **读取时机**：实施或验收 F6 第四十四片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 2 / Type Checking 形式化验证 F6 第四十四片 |
| 前置 Spec | [SPEC-0543](0543-f6-expression-use-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

将 `crates/lang-frontend/src/type_checking/source_authority.rs` 中的宿主来源能力成员查询与幂等授权/快照推进决策，以及 `crates/lang-frontend/src/type_checking/rc.rs`（`RcOperationDescriptor::result_mode`）与 `crates/lang-frontend/src/type_checking/string.rs`（`StringOperationDescriptor::receiver_mode` / `result_mode`）的内建所有权模式映射抽离至零分配共享纯内核 `crates/lang-frontend/src/type_checking/source_authority_kernel.rs`（`is_source_authorized`、`decide_source_grant`、`rc_result_mode`、`string_operation_receiver_mode`、`string_operation_result_mode`），由生产代码与 Kani harness 直接共享，补齐双轨机器证明（累计至 44 片 / 270 条 Lean 4 定理 / 125 个 Kani harness）。不改变任何类型检查语义或公开 Rust API。

### 1.1 证明对象与源码对应

共 6 条 Lean 4 定理（3 条 `unbounded` + 3 条 `complete finite domain`）：

1. **`grantCapability_idempotent`（`unbounded`）**：对任意长度已授权列表与任意 `src : Nat`，重复向同一能力通道授予同一来源严格幂等（列表与快照均不变）。
2. **`grantCapability_orthogonal_channels`（`unbounded`）**：对任意不同能力通道 `cap1 ≠ cap2` 与任意 `src, query : Nat`，向 `cap1` 授权永不改变 `cap2` 上的授权查询结果（文本、范围扩展与范围 producer 权限严格正交）。
3. **`grantCapability_snapshot_advances_iff_new`（`unbounded`）**：对任意状态与任意 `src : Nat`，环境快照版本号严格 `+1` 当且仅当该来源此前未持有该能力，否则保持原快照。
4. **`decideSourceGrant_exact_lockstep`（`complete finite domain`）**：`decideSourceGrant` 保证 `shouldInsert` 与 `shouldAdvanceSnapshot` 严格同步且等于 `!already`。
5. **`rcResultMode_exact_and_never_inout`（`complete finite domain`）**：`RcOperationKind::Share → Value`、`Value → Borrow`，且永不产出 `Inout`。
6. **`stringOperationModes_exact`（`complete finite domain`）**：`StringOperationKind::Clone` 精确保持 `Borrow` receiver 与 `Value` result，二者永不混淆。

### 1.2 Kani 有界验证（生产共享内核）

在 `crates/lang-frontend/src/type_checking/source_authority_kernel_kani.rs` 中提供 3 个零堆分配 harness：

- `verify_source_grant_idempotence_and_snapshot_lockstep_len_6`：在长度 `<= 6` 的任意符号来源序列上验证 `is_source_authorized`、`decide_source_grant` 的首次插入/快照推进与二次授权严格幂等。
- `verify_three_capability_channels_orthogonal_len_4`：在三组各长度 `<= 4` 的独立能力通道上验证单通道授权不污染另外两通道对任意符号 `query` 的查询结果。
- `verify_rc_and_string_operation_modes_exhaustive`：穷举 `RcOperationKind` 与 `StringOperationKind`，验证所有权模式映射与非 `Inout` 不变量。

## 2. 证据账本

### 2.1 Lean 4 公理审计（`#print axioms` 实测）

```text
'F6SourceAuthority.grantCapability_idempotent' depends on axioms: [propext, Classical.choice, Quot.sound]
'F6SourceAuthority.grantCapability_orthogonal_channels' depends on axioms: [propext, Quot.sound]
'F6SourceAuthority.grantCapability_snapshot_advances_iff_new' depends on axioms: [propext, Quot.sound]
'F6SourceAuthority.decideSourceGrant_exact_lockstep' depends on axioms: [propext]
'F6SourceAuthority.rcResultMode_exact_and_never_inout' depends on axioms: [propext]
'F6SourceAuthority.stringOperationModes_exact' depends on axioms: [propext]
```

### 2.2 诚实边界声明

本片证明覆盖 `source_authority_kernel.rs` 的纯规则内核与对应 Lean 4 抽象模型（其中 3 条为无界自然数/列表定理，3 条为完整有限域定理），以及 Kani 在生产 Rust 代码上的有界/全有限域符号验证；不声称对 `SourceMap` 加载路径或完整 Phase 2 类型检查器的端到端 G4 证明。

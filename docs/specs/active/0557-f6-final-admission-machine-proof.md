# SPEC-0557：F6 第五十五片 `type_checking/final_admission` 与 `check_ownership` 入口身份门及阻断错误扫描双轨证明

> **性质**：交付合同 · **状态**：in-progress · **读取时机**：实施或验收 F6 第五十五片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 2/3 / Final Admission & Ownership Entry 形式化验证 F6 第五十五片 |
| 前置 Spec | [SPEC-0556](0556-f6-extension-binding-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

将 `crates/lang-frontend/src/type_checking/final_admission.rs` 中的单文件 4 项身份准入门、单文件/编译单元共用的阻断性错误扫描，以及 `crates/lang-frontend/src/ownership_checking/mod.rs` 中 `check_ownership` 的 3 级入口身份门抽离至零分配共享纯内核 `crates/lang-frontend/src/type_checking/final_admission_kernel.rs`，严格保留短路求值与诊断错误优先级，由生产代码与 Kani harness 直接共享（累计 **55 片 / 336 条 Lean 4 定理 / 158 个 Kani harness**）。不改变任何准入行为或公开 Rust API。

### 1.1 证明对象与源码对应

共 6 条 Lean 4 定理（2 条 `unbounded` + 4 条 `complete finite domain`）：

1. **`completeFileIdentityValid_exact`（`complete finite domain`）**：单文件最终准入身份门为真当且仅当全部 4 项身份条件成立。
2. **`hasBlockingError_iff_mem_true`（`unbounded`）**：对任意长度诊断列表，`hasBlockingError` 为真当且仅当存在 `Error` 严重级诊断。
3. **`hasBlockingError_append`（`unbounded`）**：`hasBlockingError` 在任意诊断列表拼接上满足布尔或同态律。
4. **`ownershipEntryIdentity_nameMismatch_precedence`（`complete finite domain`）**：名称源码失配具有最高优先级，与后两项无关。
5. **`ownershipEntryIdentity_valid_iff_all_three`（`complete finite domain`）**：`check_ownership` 入口仅在全部 3 项条件均满足时返回 `Valid`。
6. **`ownershipEntryIdentity_typedMismatch_precedence`（`complete finite domain`）**：类型源码失配严格优先于分析身份不兼容。

### 1.2 Kani 有界验证（生产共享内核）

在 `crates/lang-frontend/src/type_checking/final_admission_kernel_kani.rs` 中提供 3 个零堆分配 harness：

- `verify_complete_file_identity_gate_and_short_circuit_exhaustive`：全布尔域验证 4 项身份门精确性与逐级短路回调次数。
- `verify_has_blocking_error_short_circuit_and_append_len_6`：在总长度 `<= 6` 的任意切片拼接上验证错误扫描同态律与首错即停。
- `verify_ownership_entry_identity_precedence_and_short_circuit_exhaustive`：全布尔域验证 3 级优先级与短路回调。

## 2. 证据账本

### 2.1 Lean 4 公理审计（`#print axioms` 实测）

```text
'F6FinalAdmission.completeFileIdentityValid_exact' depends on axioms: [propext]
'F6FinalAdmission.hasBlockingError_iff_mem_true' depends on axioms: [propext]
'F6FinalAdmission.hasBlockingError_append' depends on axioms: [propext]
'F6FinalAdmission.ownershipEntryIdentity_nameMismatch_precedence' does not depend on any axioms
'F6FinalAdmission.ownershipEntryIdentity_valid_iff_all_three' depends on axioms: [propext]
'F6FinalAdmission.ownershipEntryIdentity_typedMismatch_precedence' does not depend on any axioms
```

### 2.2 诚实边界声明

本片证明覆盖 `final_admission_kernel.rs` 的纯身份准入门与错误扫描内核及对应 Lean 4 抽象模型（2 条无界列表定理 + 4 条完整有限域定理），以及 Kani 在生产 Rust 代码上的有界穷举验证；不声称对 `walk::check` 全树遍历或 `ordered_diagnostics` 排序的端到端 G4 证明。

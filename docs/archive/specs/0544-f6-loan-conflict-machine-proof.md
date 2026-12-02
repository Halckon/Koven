# SPEC-0544：F6 第四十二片 `ownership_checking/loan_conflict` 借用冲突矩阵与访问降级双轨证明

> **性质**：交付合同 · **状态**：done · **读取时机**：实施或验收 F6 第四十二片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | done |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 3 / Ownership Checking 形式化验证 F6 第四十二片 |
| 前置 Spec | [SPEC-0543](0543-f6-borrow-return-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

将单文件借用检查器 `crates/lang-frontend/src/ownership_checking/checker/loan.rs` 与 compilation-unit 借用检查器 `crates/lang-frontend/src/ownership_checking/compilation_unit/dataflow/flow.rs` 共同依赖的借用冲突判定矩阵、Copyable 移动降级、读写/独占访问划分与字段根 `inout` 能力门控抽离至零分配共享纯内核 `crates/lang-frontend/src/ownership_checking/loan_conflict_kernel.rs`（`effective_access_kind`、`is_write_or_exclusive_access`、`access_conflicts_with_loan`、`field_root_can_inout`、`loan_conflict_message`），由两套生产借用检查器与 Kani harness 直接共享，补齐双轨机器证明（累计至 42 片 / 258 条 Lean 4 定理 / 119 个 Kani harness）。不改变任何借用检查语义、诊断文案或公开 Rust API。

### 1.1 证明对象与源码对应

全部 6 条 Lean 4 定理均为完整有限域（`complete finite domain`）穷举证明（覆盖全部 5 种 `LoanAccessKind` × 2 种 `LoanKind` × 2 种保留态及 4 种 `Option ParameterMode`）：

1. **`effectiveAccessKind_exact_and_idempotent`（`complete finite domain`）**：`Move` 仅在 `moveOnly = false` 时降级为 `Read`，其余访问保持不变，且 `effectiveAccessKind` 幂等。
2. **`accessConflicts_readers_exact`（`complete finite domain`）**：`Read` 与 `SharedLoan` 与 `Shared` loan 及预留 receiver loan 恒共存，冲突当且仅当目标为已激活（`reserved = false`）的 `Exclusive` loan。
3. **`accessConflicts_write_or_exclusive_always`（`complete finite domain`）**：`Move`、`Mutation` 与 `ExclusiveLoan` 与任意重叠 loan 恒冲突。
4. **`accessConflicts_monotone_upgrade_and_activation`（`complete finite domain`）**：从 `Shared` 升级到 `Exclusive` 或激活预留 receiver（`true → false`）恒单调，永不消除既有冲突。
5. **`isWriteOrExclusive_exact_partition`（`complete finite domain`）**：精确划分 5 类访问中的写/独占集与只读集。
6. **`fieldRootCanInout_exact`（`complete finite domain`）**：非字段根恒允许 `inout`，字段根当且仅当 `receiverMode = some .inout` 时允许。

### 1.2 Kani 有界验证（生产共享内核）

在 `crates/lang-frontend/src/ownership_checking/loan_conflict_kernel_kani.rs` 中提供 3 个零堆分配 harness：

- `verify_effective_access_and_write_partition_exhaustive`：穷举 `effective_access_kind` 幂等性与 Copyable 降级、`is_write_or_exclusive_access` 划分及诊断文案非空性。
- `verify_access_conflicts_with_loan_matrix_and_monotonicity`：穷举全部 `5 × 2 × 2` 借用冲突矩阵与升级/激活单调性。
- `verify_field_root_can_inout_exhaustive`：穷举全部 `bool × Option<ParameterMode>` 组合验证字段根 `inout` 门控。

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨 6 条定理均为 `proved (model, complete finite domain)`；Kani 轨为 `validated (bounded Rust)`。
- 不引入任何外部 Cargo 依赖；Lean 4 工程 `formal/parser/f6_loan_conflict/` 仅依赖 Lean 4 核心库（零 Mathlib）。
- 不修改现有 `ActiveLoan`、`AccessKind` 或 `Checker` 的公开 API 或行为。

## 3. 验收清单

- [x] `formal/parser/f6_loan_conflict/F6LoanConflict.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6LoanConflict.lean`（6 条 `complete finite domain` 定理，零 `sorry`、零警告）；`#print axioms` 实测：全部 6 条定理零公理依赖
- [x] `verify_effective_access_and_write_partition_exhaustive`、`verify_access_conflicts_with_loan_matrix_and_monotonicity` 与 `verify_field_root_can_inout_exhaustive` 本机 Kani 0.68.0 实跑通过（3/3 harnesses, 0 failures），`ownership_checking::loan_conflict_kernel_tests` 单测（2/2）、`cargo fmt --check`、`cargo clippy -p lang-frontend --all-targets -- -D warnings` 与 `scripts/check_rust_sizes.py --base e428bc5d` 通过
- [x] 接入 `parser-formal-f6.yml`（42 片 / 258 定理 / 119 harness），待 PR 远端主 CI 与 F6 双轨作业实跑验收后归档（已随既有 F6 PR 合入 `main` 并于 PR #511 批量归档）

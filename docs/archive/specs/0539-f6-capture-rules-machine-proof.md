# SPEC-0539：F6 第三十七片 `ownership_checking/capture_rules` 闭包捕获作用域、源码包含与传递能力半格双轨证明

> **性质**：交付合同 · **状态**：done · **读取时机**：实施或验收 F6 第三十七片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | done |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 3 / Ownership Checking 形式化验证 F6 第三十七片 |
| 前置 Spec | [SPEC-0538](0538-f6-literal-value-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

进入 Phase 3 所有权检查验证阶段，将 `crates/lang-frontend/src/ownership_checking/capture_rules.rs` 中的跨线程传递能力聚合（`combine`）、源码区间包含关系（`contains`）与词法作用域祖先判定（`is_descendant`）抽离至零分配共享纯内核 `crates/lang-frontend/src/ownership_checking/capture_rules_kernel.rs`（`combine_transferability`、`span_bounds_contain`、`scope_chain_contains`），由 `capture_rules.rs` 直接调用，补齐双轨机器证明（累计至 37 片 / 228 条 Lean 4 定理 / 104 个 Kani harness）。不改变任何所有权语义或公开 Rust API。

### 1.1 证明对象与源码对应

1. **源码包含偏序与严格递减作用域祖先链（3 条无界定理）**：
   - `span_bounds_contain` 与 `scope_chain_contains`（`crates/lang-frontend/src/ownership_checking/capture_rules_kernel.rs`）。
   - **定理 1（`spanBoundsContain_partial_order`，`unbounded`）**：`spanBoundsContain` 在同源源码区间上构成精确偏序（自反、传递、反对称），跨源恒不成立。
   - **定理 2（`scopeChainContains_sound_and_reflexive`，`unbounded`）**：对任意严格递减父链函数，`scopeChainContains` 满足自反性且与沿祖先链成员关系完全等价。
   - **定理 3（`scopeChainContains_strict_upper_bound`，`unbounded`）**：任意经 `scopeChainContains` 确认的祖先 `target` 恒满足 `target ≤ start`，确保无环作用域树上的反对称性。
2. **`Transferability` 有界并半格代数律（3 条有限域定理）**：
   - `combine_transferability`（`crates/lang-frontend/src/ownership_checking/capture_rules_kernel.rs`）。
   - **定理 4（`combine_comm_assoc_idem`，`complete finite domain`）**：`combine` 满足交换律、结合律与幂等律（构成有界并半格）。
   - **定理 5（`combine_identity_and_absorbing`，`complete finite domain`）**：`Transferable` 为双边单位元，`Error` 为双边吸收元。
   - **定理 6（`combine_eq_max_rank`，`complete finite domain`）**：在 `Transferable(0) < NotTransferable(1) < Unknown(2) < Error(3)` 严格严重度全序下，`rank (combine a b) = max (rank a) (rank b)` 对全部 16 组输入恒成立。

### 1.2 Kani 有界验证（直接生产 Rust 共享内核）

在 `crates/lang-frontend/src/ownership_checking/capture_rules_kernel_kani.rs` 中提供 3 个零堆分配 harness：

- `verify_transferability_semilattice_laws`：穷举 `Transferability` 的三元组与二元组，验证交换律、结合律、幂等律、单位元、吸收元与最大严重度秩定律。
- `verify_span_bounds_contain_partial_order`：对任意三组符号源 ID 与 `usize` 起止边界验证自反、跨源拒绝、反对称与传递性。
- `verify_scope_chain_contains_reflexive_and_bounded_len_6`（`#[kani::unwind(8)]`）：在长度 `1..=6` 的任意严格递减作用域父链上验证自反性与 `target ≤ start` 上界不变量。

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨 3 条定理为 `proved (model, unbounded)`、3 条定理为 `proved (model, complete finite domain)`；Kani 轨为 `validated (bounded Rust)`。
- 不引入任何外部 Cargo 依赖；Lean 4 工程 `formal/parser/f6_capture_rules/` 仅依赖 Lean 4 核心库（零 Mathlib）。
- 不修改现有闭包捕获收集、所有权诊断或公开 Rust API。

## 3. 验收清单

- [x] `formal/parser/f6_capture_rules/F6CaptureRules.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6CaptureRules.lean`（6 条定理：3 `unbounded` + 3 `complete finite domain`，零 `sorry`、零警告）；`#print axioms` 实测：3 条无界定理仅依赖 `[propext, Quot.sound]`，3 条有限域定理零公理依赖
- [x] `verify_transferability_semilattice_laws`、`verify_span_bounds_contain_partial_order` 与 `verify_scope_chain_contains_reflexive_and_bounded_len_6` 本机 Kani 0.68.0 实跑通过（3/3 harnesses, 0 failures），`ownership_checking::capture_rules` 单测（3/3）、`cargo fmt --check`、`cargo clippy -p lang-frontend --all-targets -- -D warnings` 与 `scripts/check_rust_sizes.py --base e428bc5d` 通过
- [x] 接入 `parser-formal-f6.yml`（37 片 / 228 定理 / 104 harness），待 PR 远端主 CI 与 F6 双轨作业实跑验收后归档（已随既有 F6 PR 合入 `main` 并于 PR #511 批量归档）

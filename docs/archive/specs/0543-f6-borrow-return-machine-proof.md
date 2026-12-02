# SPEC-0543：F6 第四十一片 `type_checking/borrow_result` 借用返回来源与文本存储原语签名双轨证明

> **性质**：交付合同 · **状态**：done · **读取时机**：实施或验收 F6 第四十一片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | done |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 2 / Type Checking 形式化验证 F6 第四十一片 |
| 前置 Spec | [SPEC-0542](0542-f6-place-overlap-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

将 `crates/lang-frontend/src/type_checking/borrow_result.rs` 中的 borrow return 来源资格与首个同名形参选择逻辑抽离至零分配共享纯内核 `crates/lang-frontend/src/type_checking/borrow_result_kernel.rs`（`receiver_allows_borrow_return`、`step_parameter_borrow_return`），并与 `crates/lang-frontend/src/type_checking/text_primitive.rs` 的封闭文本存储原语签名表（`TextPrimitiveKind::signature`）一并补齐双轨机器证明（累计至 41 片 / 252 条 Lean 4 定理 / 116 个 Kani harness）。不改变任何类型检查语义或公开 Rust API。

### 1.1 证明对象与源码对应

6 条 Lean 4 定理覆盖 3 条无界（`unbounded`）与 3 条完整有限域（`complete finite domain`）：

1. **`receiverAllowsBorrowReturn_exact`（`complete finite domain`）**：receiver 作为借用返回来源当且仅当其模式为 `some .borrow` 或 `some .inout`（拒绝 `none` 与 `some .own`）。
2. **`runParameterBorrowReturn_notFound_iff`（`unbounded`）**：对任意长度形参列表，返回 `.notFound` 当且仅当不存在同名形参。
3. **`runParameterBorrowReturn_selected_lt_length`（`unbounded`）**：凡返回 `.selected i`，恒有 `i < ps.length`。
4. **`runParameterBorrowReturn_ignores_suffix_after_first_match`（`unbounded`）**：一旦前缀存在首个同名形参，追加任意后缀均不改变最终选择/拒绝结果（验证惰性首匹配短路语义）。
5. **`textPrimitiveSignature_arity_and_types_exact`（`complete finite domain`）**：全部 5 种 `TextPrimitiveKind` 均具非空元数 `∈ [1, 3]` 及精确参数/返回类型签名。
6. **`textPrimitiveSignature_result_never_bytes`（`complete finite domain`）**：任何文本存储原语永不返回裸 `Bytes`，且所有接受 `Bytes` 的原语均为一元。

### 1.2 Kani 有界验证（生产共享内核）

在 `crates/lang-frontend/src/type_checking/borrow_result_kernel_kani.rs` 中提供 3 个零堆分配 harness：

- `verify_receiver_and_step_parameter_borrow_return_exhaustive`：穷举全部 `Option<ParameterMode>` 与 `bool × bool`，验证 `receiver_allows_borrow_return` 与 `step_parameter_borrow_return`。
- `verify_run_parameter_borrow_return_first_match_len_6`：在长度 `≤ 6` 的任意形参序列上验证首匹配语义、`idx < len` 边界与 `OwnedParameter` 拒绝。
- `verify_text_primitive_signatures_exhaustive`：穷举全部 5 种 `TextPrimitiveKind`，直接验证生产 `TextPrimitiveKind::signature()` 的元数与类型合同。

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨 3 条定理为 `proved (model, unbounded)`、3 条定理为 `proved (model, complete finite domain)`；Kani 轨为 `validated (bounded Rust)`。
- 不引入任何外部 Cargo 依赖；Lean 4 工程 `formal/parser/f6_borrow_return/` 仅依赖 Lean 4 核心库（零 Mathlib）。
- 不修改现有 `BorrowReturnContract`、`resolve_borrow_return` 或 `TextPrimitiveKind` 的公开 API 或行为。

## 3. 验收清单

- [x] `formal/parser/f6_borrow_return/F6BorrowReturn.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6BorrowReturn.lean`（6 条定理：3 `unbounded` + 3 `complete finite domain`，零 `sorry`、零警告）；`#print axioms` 实测：`receiverAllowsBorrowReturn_exact` 与 `textPrimitiveSignature_arity_and_types_exact` 零公理依赖，`runParameterBorrowReturn_ignores_suffix_after_first_match` 与 `textPrimitiveSignature_result_never_bytes` 仅依赖 `[propext]`，`runParameterBorrowReturn_notFound_iff` 仅依赖 `[propext, Quot.sound]`，`runParameterBorrowReturn_selected_lt_length` 仅依赖 `[propext, Classical.choice, Quot.sound]`
- [x] `verify_receiver_and_step_parameter_borrow_return_exhaustive`、`verify_run_parameter_borrow_return_first_match_len_6` 与 `verify_text_primitive_signatures_exhaustive` 本机 Kani 0.68.0 实跑通过（3/3 harnesses, 0 failures），`type_checking::borrow_result_kernel_tests` 单测（2/2）、`cargo fmt --check`、`cargo clippy -p lang-frontend --all-targets -- -D warnings` 与 `scripts/check_rust_sizes.py --base e428bc5d` 通过
- [x] 接入 `parser-formal-f6.yml`（41 片 / 252 定理 / 116 harness），待 PR 远端主 CI 与 F6 双轨作业实跑验收后归档（已随既有 F6 PR 合入 `main` 并于 PR #511 批量归档）

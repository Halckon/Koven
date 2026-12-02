# SPEC-0537：F6 第三十五片 `type_checking/argument_mapping` 实参映射与参数模式兼容性双轨证明

> **性质**：交付合同 · **状态**：done · **读取时机**：实施或验收 F6 第三十五片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | done |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 2 / Type Checking 形式化验证 F6 第三十五片 |
| 前置 Spec | [SPEC-0536](0536-f6-name-resolution-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0536](0536-f6-name-resolution-machine-proof.md) 进入 Phase 2 类型检查验证阶段，将单文件与 compilation-unit checker 共用的确定性实参映射与参数传递模式判定抽离至零分配共享纯内核 `crates/lang-frontend/src/type_checking/argument_mapping_kernel.rs`（`step_argument_mapping`、`is_mapping_complete`、`argument_mode_matches`、`requires_inout_place_check`），由 `crates/lang-frontend/src/type_checking/argument_mapping.rs` 直接共享，补齐双轨机器证明（累计至 35 片 / 216 条 Lean 4 定理 / 98 个 Kani harness）。不改变任何现有类型检查语义、短路求值顺序或公开 Rust API。

### 1.1 证明对象与源码对应

1. **实参位置/具名映射的双射性、元数校验与顺序约束（4 条无界定理）**：
   - `step_argument_mapping` 与 `is_mapping_complete`（`crates/lang-frontend/src/type_checking/argument_mapping_kernel.rs`，由 `map_arguments` 直接调用）。
   - **定理 1（`mapArguments_sound_bijection_and_count`，`unbounded`）**：对任意形参数量 `paramCount` 与任意实参序列，若 `mapArguments` 返回 `some idxs`，则 `idxs.length = paramCount`、每个下标严格 `< paramCount` 且 `idxs.Nodup`（构成 `0..paramCount` 的精确置换/双射）。
   - **定理 2（`mapArguments_rejects_arity_mismatch`，`unbounded`）**：只要实参数量 `args.length ≠ paramCount`，`mapArguments` 恒返回 `none`。
   - **定理 3（`stepArgument_rejects_positional_after_named`，`unbounded`）**：一旦出现具名实参（`sawNamed = true`），后续任意位置实参（`none`）恒被拒绝。
   - **定理 4（`mapArguments_positional_identity`，`unbounded`）**：对任意 `n`，恰好 `n` 个纯位置实参的调用恒成功，并精确输出恒等映射 `List.range n`。
2. **实参传递模式兼容性与 `inout` 短路等价性（2 条有限域定理）**：
   - `argument_mode_matches` 与 `requires_inout_place_check`（`crates/lang-frontend/src/type_checking/argument_mapping_kernel.rs`）。
   - **定理 5（`argumentModeMatches_exact_spec`，`complete finite domain`）**：在 `Option ArgModeTag × ParameterMode × Bool` 全有限域上精确刻画允许的模式组合，且显式 `own` 实参标记恒不匹配任何形参模式。
   - **定理 6（`requiresInoutPlaceCheck_sound_shortcircuit`，`complete finite domain`）**：当 `requiresInoutPlaceCheck` 为 `false` 时，`argumentModeMatches` 与 `isInoutPlace` 取值无关，证明跳过 `is_inout_place` 求值的短路优化保持语义完全等价。

### 1.2 Kani 有界验证（直接生产 Rust 共享内核）

在 `crates/lang-frontend/src/type_checking/argument_mapping_kernel_kani.rs` 中提供 3 个零堆分配 harness：

- `verify_argument_mode_matches_and_shortcircuit`：穷举 `argument_mode_matches` 与 `requires_inout_place_check` 的全组合并验证显式 `own` 恒拒绝及短路等价性。
- `verify_argument_mapping_bijection_and_errors_len_5`（`#[kani::unwind(7)]`）：对 `param_count, arg_count ≤ 5` 的任意位置/未知具名/合法具名实参序列验证生产 `step_argument_mapping` 的无重复双射性、越界/重复拒绝及具名后位置实参必报 `StepError::Named`。
- `verify_positional_mapping_is_identity_len_5`（`#[kani::unwind(7)]`）：对 `param_count ≤ 5` 验证纯位置调用输出恒等映射 `0..param_count`，且再追加位置实参恒报 `StepError::Arity`。

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨 4 条定理为 `proved (model, unbounded)`、2 条定理为 `proved (model, complete finite domain)`；Kani 轨为 `validated (bounded Rust)`。
- 不引入任何外部 Cargo 依赖；Lean 4 工程 `formal/parser/f6_argument_mapping/` 仅依赖 Lean 4 核心库（零 Mathlib）。
- 不修改现有类型检查诊断、实参映射错误优先级或公开 Rust API。

## 3. 验收清单

- [x] `formal/parser/f6_argument_mapping/F6ArgumentMapping.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6ArgumentMapping.lean`（6 条定理：4 `unbounded` + 2 `complete finite domain`，零 `sorry`、零警告）；`#print axioms` 实测：4 条无界定理仅依赖 `[propext, Quot.sound]`，2 条有限域定理零公理依赖
- [x] `verify_argument_mode_matches_and_shortcircuit`、`verify_argument_mapping_bijection_and_errors_len_5` 与 `verify_positional_mapping_is_identity_len_5` 本机 Kani 0.68.0 实跑通过（3/3 harnesses, 0 failures），`type_checking::argument_mapping` 单测（2/2）、`cargo fmt --check`、`cargo clippy -p lang-frontend --all-targets -- -D warnings` 与 `scripts/check_rust_sizes.py --base e428bc5d` 通过
- [x] 接入 `parser-formal-f6.yml`（35 片 / 216 定理 / 98 harness），待 PR 远端主 CI 与 F6 双轨作业实跑验收后归档（已随既有 F6 PR 合入 `main` 并于 PR #511 批量归档）

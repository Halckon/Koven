# SPEC-0530：F6 第二十八片 `recovery` 声明主恢复循环与 `trial/recovery` 类型列表闭合双轨证明

> **性质**：交付合同 · **状态**：done · **读取时机**：实施或验收 F6 第二十八片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | done |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 1 / Parser 形式化验证 F6 第二十八片 |
| 前置 Spec | [SPEC-0529](0529-f6-when-compound-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0529](0529-f6-when-compound-machine-proof.md) 确立的「Lean 4 模型证明 + Kani 有界生产 Rust 符号验证 + 路径触发轻量 CI」双轨路线，收口原设计 §1 候选 C 剩余的 `crates/lang-frontend/src/parser/engine/recovery.rs` 主恢复循环（`recover_declaration_tokens` / `recover_declaration_region`）与 `crates/lang-frontend/src/parser/trial/recovery.rs`（`recovery_type_list_closer`）核心状态机与守卫判定，将零分配纯内核提取至同级模块 `crates/lang-frontend/src/parser/engine/recovery/declaration_recovery.rs` 与 `trial/recovery.rs` 并补齐双轨机器证明（累计至 28 片 / 174 条 Lean 4 定理 / 77 个 Kani harness）。保持 `recovery.rs` 低于 1000 物理行上限，不改变任何现有解析行为、AST 或诊断。

### 1.1 证明对象与源码对应

1. **主恢复循环良基推进、`paired_groups` 严格嵌套与耦合 `(owners, delimiters)` 栈基线不变量（前 3 条无界定理）**：
   - `recovery_should_stop_at_eof_or_proven_closer`、`can_push_paired_group_closer` 与 `recovery_owner_baseline`（`crates/lang-frontend/src/parser/engine/recovery/declaration_recovery.rs`）：由 `recover_declaration_tokens`（`recovery.rs`）直接调用。
   - **定理 1（`recoveryLoop_well_founded_progress`，`unbounded`）**：每条非 `break` 路径都将游标严格推进到 `nextIdx > idx`（`nextIdx ≤ len`），度量 `len - idx` 严格递减，任意步数序列保持 `start ≤ final ≤ len`。
   - **定理 2（`pairedGroupPush_strictly_decreasing_and_bounded`，`unbounded`）**：从空栈出发，在 `canPushPairedGroupCloser` 守卫下的任意压栈/弹栈序列始终保持 `paired_groups` 闭合下标从栈顶到栈底严格递增（`inner < outer`），且在 `proven_type_closer = some limit` 时所有元素严格小于 `limit`。
   - **定理 3（`ownerDelimiterStack_baseline_invariant`，`unbounded`）**：对任意 `PushOwner` / `PopOwner`（及终端事件截断）/ `PushDelim` / `PopDelim` 序列，所有词法 owner 记录的 `delimiter_baseline` 单调非减且 `≤ delimiters.len()`，`PopDelim` 永不越过最内层 owner 的基线。
2. **`trial/recovery.rs` 类型列表闭合分派（无界）与词法效果/归属/配对/屏蔽守卫（有限域）**：
   - `recovery_type_list_action`（`crates/lang-frontend/src/parser/trial/recovery.rs`）：**定理 4（`recoveryTypeListAction_spec`，`unbounded`）** 证明对任意 `Option CallTrial × Bool`，`Match` 与 `NoMatch(some c)` 恒返回 `Found(c)`，`NoMatch(none)` 仅在 `allow_poison = true` 时进入 `FallbackPoisonScan`（保持延迟初始化短路），`none` 恒返回 `None`。
   - `classify_recovery_token_effect`（`declaration_recovery.rs`）：**定理 5（`recoveryTokenEffect_spec`，`complete finite domain`）** 刻画 7 路词法状态效果及 `(`/`)`、`[`/`]`、`{`/`}` 开闭符号配对。
   - `supertype_header_owner`、`may_pair_recovery_group`、`recovery_delimiter_shield_flags` 与 `recovery_should_accept_soft_comma`（`declaration_recovery.rs`）：**定理 6（`supertypeHeaderOwner_and_pairingGuards_spec`，`complete finite domain`）** 刻画 `File > Member > Declaration` 归属优先级、`{` 仅在文件级尖括号类型参数上下文才允许配对（永不在 supertype suffix 中配对）、空 `paired_groups` 清除屏蔽标志与未闭合尖括号下软逗号抑制规则。

### 1.2 Kani 有界验证（直接生产 Rust 共享内核）

在 `crates/lang-frontend/src/parser/engine/recovery/declaration_recovery_kani.rs` 中提供 3 个零堆分配 harness，使用 `#[deny(unreachable_patterns)]` 穷举生产 `LexemeKind` / `Symbol` 与独立预期分类器：

- `verify_owner_and_paired_group_stack_invariants_len_6`（`#[kani::unwind(8)]`）：在长度 `≤ 6` 的任意符号操作序列下验证耦合 `(owners, delimiters, paired_groups)` 栈的基线单调性、不越界弹出、闭合下标严格递减与 `< proven_type_closer` 上界。
- `verify_recovery_type_list_action_and_token_effect_exhaustive`：验证任意 `Option<CallTrial> × bool` 下的 `recovery_type_list_action`，以及全量 `LexemeKind` 穷举下的 `recovery_should_stop_at_eof_or_proven_closer` 与 `classify_recovery_token_effect`。
- `verify_supertype_owner_and_pairing_and_shield_guards_exhaustive`：符号 `DeclarationStops(u32)` + 全量 `Option<Symbol>` 穷举验证 `supertype_header_owner`、`may_pair_recovery_group`、`recovery_delimiter_shield_flags` 与 `recovery_should_accept_soft_comma`。

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨 4 条定理为 `proved (model, unbounded)`、2 条定理为 `proved (model, complete finite domain)`；Kani 轨为 `validated (bounded Rust)`。
- 不引入任何外部 Cargo 依赖；Lean 4 工程 `formal/parser/f6_declaration_recovery/` 仅依赖 Lean 4 核心库（零 Mathlib）。
- 不修改现有解析行为、诊断文本或公开 Rust API。

## 3. 验收清单

- [x] `formal/parser/f6_declaration_recovery/F6DeclarationRecovery.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6DeclarationRecovery.lean`（6 条定理：4 `unbounded` + 2 `complete finite domain`，零 `sorry`、零警告）；`#print axioms` 实测：`recoveryLoop_well_founded_progress` 与 `ownerDelimiterStack_baseline_invariant` 仅依赖 `[propext, Quot.sound]`，`pairedGroupPush_strictly_decreasing_and_bounded` 仅依赖 `[propext]`，`recoveryTypeListAction_spec`、`recoveryTokenEffect_spec` 与 `supertypeHeaderOwner_and_pairingGuards_spec` 零公理依赖
- [x] `verify_owner_and_paired_group_stack_invariants_len_6`、`verify_recovery_type_list_action_and_token_effect_exhaustive` 与 `verify_supertype_owner_and_pairing_and_shield_guards_exhaustive` 本机 Kani 0.68.0 实跑通过（3/3 harnesses, 0 failures），`recovery::declaration_recovery_tests`（3/3，含生产 `parse_file` 受损超类型恢复用例）单测、`cargo fmt --check`、`cargo clippy -p lang-frontend --all-targets -- -D warnings` 与 `scripts/check_rust_sizes.py --base e428bc5d`（`recovery.rs` 956 行）通过
- [x] 接入 `parser-formal-f6.yml`（28 片 / 174 定理 / 77 harness），待 PR 远端主 CI 与 F6 双轨作业实跑验收后归档（已随既有 F6 PR 合入 `main` 并于 PR #511 批量归档）

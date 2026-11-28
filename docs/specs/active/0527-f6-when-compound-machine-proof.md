# SPEC-0527：F6 第二十七片 `when_boundary/compound` 复合选择器栈扫描、分组延续与元素动作双轨证明

> **性质**：交付合同 · **状态**：in-progress · **读取时机**：实施或验收 F6 第二十七片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 1 / Parser 形式化验证 F6 第二十七片 |
| 前置 Spec | [SPEC-0526](../../archive/specs/0526-f6-boundary-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0526](../../archive/specs/0526-f6-boundary-machine-proof.md) 确立的「Lean 4 模型证明 + Kani 有界生产 Rust 符号验证 + 路径触发轻量 CI」双轨路线，对 `crates/lang-frontend/src/parser/engine/when_boundary/compound.rs` 中同层 `when` 复合选择器后缀扫描与分组形态内核提取零分配共享纯函数，补齐双轨机器证明（累计至 27 片 / 168 条 Lean 4 定理 / 74 个 Kani harness），同时顺手清理 `boundary_kani.rs:346` 在 Kani nightly 下的 `semicolon_in_expressions_from_non_local_macros` 告警。不改变任何现有解析行为、AST 或诊断。

### 1.1 证明对象与源码对应

1. **`CompoundScan` 栈与拒绝集不变量（4 条无界定理中的前 3 条）**：
   - `compound_scan_should_pop_on_leave_then` / `compound_scan_arrow_boundary` / `compound_scan_publish_entry`（`crates/lang-frontend/src/parser/engine/when_boundary/compound.rs`）：生产 `CompoundScan::leave_then`、`reach_arrow` 与 `publish` 直接共享。
   - **定理 1（`compoundScan_preserves_first_and_conservation`，`unbounded`）**：对任意初始边界 `first : Nat` 与任意事件序列 `evs : List CompoundEvent`，栈底 `(first, 0)` 始终保留在 `pending` 末尾（永不进入 `rejected`），且 `pending.length + rejected.length = 1 + countAddCandidate evs`。
   - **定理 2（`compoundScan_leaveThen_removes_ge_and_zero_noop`，`unbounded`）**：`leaveThen 0` 为恒等操作；对 `elseDepth > 0`，`leaveThen` 弹出所有尾部 `depth >= elseDepth` 候选，使剩余栈顶（若非空）严格满足 `depth < elseDepth`。
   - **定理 3（`compoundScan_reachArrow_and_collect_monotone`，`unbounded`）**：`reachArrow elseDepth` 选中栈顶 `raw` 当且仅当栈顶深度等于 `elseDepth`；且 `collect = false`（`leaveBodyExpr` 之后）在任意后续事件序列下保持单调不变。
2. **分组选择器索引步进（无界）与起始/后继/内部词法动作分类（有限域）**：
   - `group_selector_index_step`（`compound.rs`）：**定理 4（`groupSelectorIndexStep_spec`，`unbounded`）** 证明对任意 `index closer : Nat` 与 `nonempty : Bool`，`index = closer → some nonempty`、`index > closer → some false`、`index < closer → none`。
   - `is_separated_group_opener`、`grouped_selector_follower_action` 与 `group_selector_opener_always_valid`（`compound.rs`）：**定理 5（`separatedGroupOpener_and_followerAction_spec`，`complete finite domain`）** 刻画分离分组起始符（`(` / `{`）、后继延续三路动作（`{` 同行检查、`,` 直接延续、其余检查后缀/中缀）与 `{` 恒有效规则，并保持生产 `grouped_selector_can_continue` 原有短路求值。
   - `group_selector_token_action`（`compound.rs`）：**定理 6（`groupSelectorTokenAction_spec`，`complete finite domain`）** 刻画 `scan_group_selector_shape` 的六路词法分派（`Reject` / `SkipGroup` / `SkipSuperMember` / `CheckTypedCall` / `SkipString` / `CheckCastOrTypeTest`）及与 `is_separated_group_opener` 的一致性，保持原有短路求值（仅在未命中前五类时查询 `infix_rule`）。

### 1.2 Kani 有界验证（直接生产 Rust 共享内核）

在 `crates/lang-frontend/src/parser/engine/when_boundary/compound_kani.rs` 中提供 3 个零堆分配 harness，使用 `#[deny(unreachable_patterns)]` 穷举生产 `TokenKind` / `LexemeKind` 全变体与独立预期分类器（不复用生产表）：

- `verify_compound_scan_invariants_len_6`（`#[kani::unwind(8)]`）：在长度 `≤ 6` 的任意符号事件序列下验证共享 `CompoundScan` 步进的栈底保留、计数守恒、`leave_then` 后置条件、`collect` 单调性与 `reach_arrow` / `publish` 一致性。
- `verify_separated_group_opener_and_follower_action_exhaustive`：全量 `TokenKind` / `LexemeKind` 穷举验证 `is_separated_group_opener`、`grouped_selector_follower_action` 与 `group_selector_opener_always_valid`。
- `verify_group_selector_index_step_and_token_action_exhaustive`：符号验证 `group_selector_index_step` 并全量 `LexemeKind` 穷举验证 `group_selector_token_action`。

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨 4 条定理为 `proved (model, unbounded)`、2 条定理为 `proved (model, complete finite domain)`；Kani 轨为 `validated (bounded Rust)`。
- 不引入任何外部 Cargo 依赖；Lean 4 工程 `formal/parser/f6_when_compound/` 仅依赖 Lean 4 核心库（零 Mathlib）。
- 不修改现有解析行为、诊断文本或公开 Rust API。

## 3. 验收清单

- [x] `formal/parser/f6_when_compound/F6WhenCompound.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6WhenCompound.lean`（6 条定理：4 `unbounded` + 2 `complete finite domain`，零 `sorry`、零警告）；`#print axioms` 实测：`compoundScan_preserves_first_and_conservation`、`compoundScan_leaveThen_removes_ge_and_zero_noop` 与 `groupSelectorIndexStep_spec` 仅依赖 `[propext, Quot.sound]`，`compoundScan_reachArrow_and_collect_monotone` 仅依赖 `[propext]`，`separatedGroupOpener_and_followerAction_spec` 与 `groupSelectorTokenAction_spec` 零公理依赖
- [x] `verify_compound_scan_invariants_len_6`、`verify_separated_group_opener_and_follower_action_exhaustive`、`verify_group_selector_index_step_and_token_action_exhaustive` 与 `verify_modifier_start_min_and_angle_comma_and_supertype_recovery` 本机 Kani 0.68.0 实跑通过（4/4 harnesses, 0 failures，且 `boundary_kani.rs:346` nightly 告警已消除），`when_boundary::compound_tests`（3/3，含生产 `parse_block` 端到端用例）单测、`cargo fmt --check`、`cargo clippy -p lang-frontend --all-targets -- -D warnings` 与 `scripts/check_rust_sizes.py --base e428bc5d` 通过
- [ ] 接入 `parser-formal-f6.yml`（27 片 / 168 定理 / 74 harness），待 PR 远端主 CI 与 F6 双轨作业实跑验收后归档

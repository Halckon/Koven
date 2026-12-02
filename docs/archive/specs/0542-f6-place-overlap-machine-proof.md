# SPEC-0542：F6 第四十片 `ownership_checking/place_overlap` 逻辑 Place 重叠与元素索引别名双轨证明

> **性质**：交付合同 · **状态**：done · **读取时机**：实施或验收 F6 第四十片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | done |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 3 / Ownership Checking 形式化验证 F6 第四十片 |
| 前置 Spec | [SPEC-0541](0541-f6-constant-value-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

将单文件 `crates/lang-frontend/src/ownership_checking/model.rs`（`OwnershipPlace::overlaps`、`OwnershipPlace::push_field`、`ElementIndexIdentity::may_alias`）与 compilation-unit `crates/lang-frontend/src/ownership_checking/compilation_unit/place.rs`（`UnitOwnershipPlace::overlaps`、`UnitOwnershipPlace::push_field`）共同依赖的逻辑 place 重叠与元素索引别名判定抽离至零分配泛型共享纯内核 `crates/lang-frontend/src/ownership_checking/place_overlap_kernel.rs`（`element_index_may_alias`、`can_push_field`、`places_overlap`），由两套生产 place 实现与 Kani harness 直接共享，补齐双轨机器证明（累计至 40 片 / 246 条 Lean 4 定理 / 113 个 Kani harness）。不改变任何所有权重叠判定语义或公开 Rust API。

### 1.1 证明对象与源码对应

全部 6 条 Lean 4 定理均为无界（`unbounded`）结构归纳证明（覆盖任意根类型 `α`、任意长度字段路径与任意长度逻辑元素索引路径）：

1. **`elementMayAlias_refl_symm_unknown`（`unbounded`）**：`elementMayAlias` 具有自反性与对称性，`unknown` 与任意索引兼容，两个 `known` 索引兼容当且仅当数值相等。
2. **`placesOverlap_refl`（`unbounded`）**：任意 place 恒与自身重叠。
3. **`placesOverlap_symm`（`unbounded`）**：对任意根、任意字段路径与任意元素路径，`placesOverlap a b = placesOverlap b a` 恒成立。
4. **`placesOverlap_distinct_root_false`（`unbounded`）**：不同根绑定的两个 place 恒不重叠。
5. **`placesOverlap_strict_field_prefix`（`unbounded`）**：同根且一方字段路径为另一方的严格前缀时，无论元素路径如何恒重叠。
6. **`placesOverlap_equal_fields_iff_elements_zip`（`unbounded`）**：同根且字段路径完全相同时，重叠性精确归约为逐层元素索引的 `zipAll elementMayAlias`。

### 1.2 Kani 有界验证（生产共享内核）

在 `crates/lang-frontend/src/ownership_checking/place_overlap_kernel_kani.rs` 中提供 3 个零堆分配 harness：

- `verify_element_index_may_alias_laws`：验证 `element_index_may_alias` 的自反性、对称性、`Unknown` 吸收与 `Known` 精确判等。
- `verify_places_overlap_refl_symm_and_root_disjoint_len_4`：在长度 `≤ 4` 的任意字段与元素路径上验证 `places_overlap` 的自反性、对称性与异根不相交。
- `verify_places_overlap_prefix_and_disjoint_element_len_4`：在长度 `≤ 4` 的路径上验证严格字段前缀恒重叠、同字段不同 `Known` 索引不相交，以及 `can_push_field` 门控等价性。

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨 6 条定理均为 `proved (model, unbounded)`；Kani 轨为 `validated (bounded Rust)`。
- 不引入任何外部 Cargo 依赖；Lean 4 工程 `formal/parser/f6_place_overlap/` 仅依赖 Lean 4 核心库（零 Mathlib）。
- 不修改现有 `OwnershipPlace`、`UnitOwnershipPlace` 或 `ElementIndexIdentity` 的公开 API 或行为。

## 3. 验收清单

- [x] `formal/parser/f6_place_overlap/F6PlaceOverlap.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6PlaceOverlap.lean`（6 条 `unbounded` 定理，零 `sorry`、零警告）；`#print axioms` 实测：`placesOverlap_distinct_root_false` 仅依赖 `[propext]`，`placesOverlap_strict_field_prefix` 仅依赖 `[propext, Classical.choice, Quot.sound]`，其余 4 条定理仅依赖 `[propext, Quot.sound]`
- [x] `verify_element_index_may_alias_laws`、`verify_places_overlap_refl_symm_and_root_disjoint_len_4` 与 `verify_places_overlap_prefix_and_disjoint_element_len_4` 本机 Kani 0.68.0 实跑通过（3/3 harnesses, 0 failures），`ownership_checking::place_overlap_kernel_tests` 单测（2/2）、`cargo fmt --check`、`cargo clippy -p lang-frontend --all-targets -- -D warnings` 与 `scripts/check_rust_sizes.py --base e428bc5d` 通过
- [x] 接入 `parser-formal-f6.yml`（40 片 / 246 定理 / 113 harness），待 PR 远端主 CI 与 F6 双轨作业实跑验收后归档（已随既有 F6 PR 合入 `main` 并于 PR #511 批量归档）

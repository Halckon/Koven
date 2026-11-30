# SPEC-0536：F6 第三十四片 `name_resolution` 作用域链、插入重载与引用优先级双轨证明

> **性质**：交付合同 · **状态**：done · **读取时机**：实施或验收 F6 第三十四片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | done |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 2 / Name Resolution 形式化验证 F6 第三十四片 |
| 前置 Spec | [SPEC-0535](0535-f6-diagnostic-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

进入 Phase 2 语义分析验证阶段，将单文件名称解析器 `crates/lang-frontend/src/name_resolution/` 中的核心纯判定抽离至零分配共享纯内核 `crates/lang-frontend/src/name_resolution/kernel.rs`：包括外部环境声明路由与重载冲突判定（`external_namespace`、`decide_external_declare`）、词法作用域插入/函数重载追加/合成 `it` 覆盖判定（`decide_scope_insert`）、引用解析优先级与 `Type` 命名空间隔离（`select_reference_resolution`）、companion 常量禁用实例成员判定（`is_forbidden_companion_constant_binding`）及严格递减词法父链查找（`lookup_scope_chain_first_hit`），由 `model.rs`、`resolver.rs` 与 `resolver/constant_context.rs` 直接共享，补齐双轨机器证明（累计至 34 片 / 210 条 Lean 4 定理 / 95 个 Kani harness）。不改变任何现有名称解析语义、诊断或公开 Rust API。

### 1.1 证明对象与源码对应

1. **词法作用域链查找与外部声明前缀兼容性（2 条无界定理）**：
   - `lookup_scope_chain_first_hit`（`crates/lang-frontend/src/name_resolution/kernel.rs`，由 `Resolver::lookup` 直接调用）与 `ExternalDeclarations::has_compatible_ids`（`crates/lang-frontend/src/name_resolution/model.rs`）。
   - **定理 1（`lookupScopeChain_sound_and_innermost`，`unbounded`）**：对任意严格递减父链函数与任意命中谓词，`lookupScopeChain` 必然终止，返回 `some s` 当且仅当 `s` 是沿祖先链距离 `start` 最近（最内层）的命中作用域，返回 `none` 当且仅当整条祖先链均未命中。
   - **定理 2（`compatiblePrefix_refl_symm_append`，`unbounded`）**：任意两个外部声明序列的前缀兼容性具有自反性、对称性，并在任意追加后保持成立。
2. **外部声明、作用域插入、引用优先级与 companion 常量禁用判定（4 条有限域定理）**：
   - **定理 3（`decideExternalDeclare_namespace_and_overload`，`complete finite domain`）**：`Type` 路由至 `Namespace::Type`，`Value`/`Function` 路由至 `Namespace::Value`；仅 `(some functions, function)` 触发重载追加，其余已有绑定一律冲突。
   - **定理 4（`decideScopeInsert_exact_partition`，`complete finite domain`）**：作用域插入动作精确划分首次插入、函数重载追加、非函数覆盖合成 `it` 与重复声明诊断四类，函数声明永不覆盖合成 `it`。
   - **定理 5（`selectReferenceResolution_precedence_and_type_isolation`，`complete finite domain`）**：词法作用域恒优先于外部环境；`Type` 命名空间永不落入 `PayloadCandidates` 或 `LaterLocal`。
   - **定理 6（`isForbiddenCompanionConstantBinding_exact`，`complete finite domain`）**：覆盖全部 13 种 `SymbolKind` 与双命名空间，精确刻画 companion 常量禁止引用的实例绑定（`Value` 命名空间中的函数重载集，或 `Field` / `TypeParameter`）。

### 1.2 Kani 有界验证（直接生产 Rust 共享内核）

在 `crates/lang-frontend/src/name_resolution/kernel_kani.rs` 中提供 3 个零堆分配 harness：

- `verify_external_declare_and_scope_insert_exact`：穷举 `external_namespace`、`decide_external_declare` 与 `decide_scope_insert` 的全部组合并对照独立规范断言。
- `verify_reference_resolution_and_companion_forbidden_exact`：穷举 `select_reference_resolution` 的全部优先级组合及全部 13 种 `SymbolKind` 下 `is_forbidden_companion_constant_binding` 的精确判定。
- `verify_lookup_scope_chain_innermost_len_6`（`#[kani::unwind(8)]`）：在长度 `1..=6` 的任意严格递减无环作用域父链与命中表上验证生产 `lookup_scope_chain_first_hit` 返回最内层命中作用域。

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨 2 条定理为 `proved (model, unbounded)`、4 条定理为 `proved (model, complete finite domain)`；Kani 轨为 `validated (bounded Rust)`。
- 不引入任何外部 Cargo 依赖；Lean 4 工程 `formal/parser/f6_name_resolution/` 仅依赖 Lean 4 核心库（零 Mathlib）。
- 不修改现有单文件名称解析或 compilation-unit 名称解析的公开 API 与行为。

## 3. 验收清单

- [x] `formal/parser/f6_name_resolution/F6NameResolution.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6NameResolution.lean`（6 条定理：2 `unbounded` + 4 `complete finite domain`，零 `sorry`、零警告）；`#print axioms` 实测：`lookupScopeChain_sound_and_innermost` 仅依赖 `[propext, Quot.sound]`，`compatiblePrefix_refl_symm_append` 仅依赖 `[propext]`，其余 4 条有限域定理零公理依赖
- [x] `verify_external_declare_and_scope_insert_exact`、`verify_reference_resolution_and_companion_forbidden_exact` 与 `verify_lookup_scope_chain_innermost_len_6` 本机 Kani 0.68.0 实跑通过（3/3 harnesses, 0 failures），`name_resolution::` 单测（3/3）、`cargo fmt --check`、`cargo clippy -p lang-frontend --all-targets -- -D warnings` 与 `scripts/check_rust_sizes.py --base e428bc5d` 通过
- [x] 接入 `parser-formal-f6.yml`（34 片 / 210 定理 / 95 harness），待 PR 远端主 CI 与 F6 双轨作业实跑验收后归档（已随既有 F6 PR 合入 `main` 并于 PR #511 批量归档）

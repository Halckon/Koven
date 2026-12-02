# SPEC-0573：F6 第七十一片 `lang-lsp/source_set` ADR-0021 头部元数据优先级、路径段校验与逻辑路径结构守卫双轨证明

> **性质**：交付合同 · **状态**：in-progress · **读取时机**：实施或验收 F6 第七十一片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 6 / `lang-lsp` 形式化验证 F6 第七十一片 |
| 前置 Spec | [SPEC-0572](0572-f6-lsp-workspace-manifest-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0572](0572-f6-lsp-workspace-manifest-machine-proof.md) 推进轨道 B，对 `crates/lang-lsp/src/source_set.rs` 的 ADR-0021 v1 头部元数据校验优先级与零堆分配字节级逻辑路径结构校验提取共享纯内核 `crates/lang-lsp/src/source_set_kernel.rs`，补齐双轨机器证明（累计至 71 片 / 432 条 Lean 4 定理 / 206 个 Kani harness）。不改变任何现有 `SourceSetConfig` 解析或错误消息行为。

### 1.1 证明对象与源码对应

- `validate_source_set_meta`（`source_set_kernel.rs` ↔ `SourceSetConfig::parse`）：
  - **定理 1（`validateSourceSetMeta_schema_precedence`，`unbounded`）**：schema 不匹配时严格优先返回 `InvalidSchema`，与 version 取值无关。
  - **定理 2（`validateSourceSetMeta_ok_iff`，`unbounded`）**：头部校验通过当且仅当 `schemaMatches = true ∧ version = some 1`。
- `logical_path_segment_valid` 与 `logical_path_bytes_valid`（`source_set_kernel.rs` ↔ `validate_logical_path`）：
  - **定理 3（`segmentValid_rejects_empty_dot_dotdot`，`unbounded`）**：空段、`.`、`..` 恒被拒绝。
  - **定理 4（`segmentsValid_iff_forall`，`unbounded`）**：分段列表校验通过当且仅当其中每一段均满足 `segmentValid`。
  - **定理 5（`logicalPathValid_structural_guards`，`unbounded`）**：通过校验的逻辑路径必然非空、不以 `/` 开头、不含 `\` 且以 `.ko` 结尾。
- ADR-0021 v1 字段白名单：
  - **定理 6（`knownFieldSets_disjoint`，`complete finite domain`）**：顶层 `sourceSet` 4 字段与单条 `source` 4 字段名称两两不相交。

### 1.2 Kani 有界验证（直接生产 Rust 共享内核）

在 `crates/lang-lsp/src/source_set_kernel_kani.rs` 提供 3 个零堆分配 harness：
- `verify_lsp_source_set_meta_precedence_full_u64`
- `verify_lsp_source_set_segment_valid_len_4`（`#[kani::unwind(6)]`）
- `verify_lsp_source_set_logical_path_bytes_len_7`（`#[kani::unwind(9)]`）

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨 5 条定理为 `proved (model, unbounded)`、1 条定理为 `proved (model, complete finite domain)`；Kani 轨为 `validated (bounded Rust)`。
- 不引入任何外部 Cargo 依赖；Lean 4 工程 `formal/parser/f6_lsp_source_set/` 仅依赖 Lean 4 核心库（零 Mathlib）。
- 不修改任何 ADR-0021 v1 source-set 解析规则或错误文案。

## 3. 验收清单

- [x] `formal/parser/f6_lsp_source_set/F6LspSourceSet.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6LspSourceSet.lean`（6 条定理：5 `unbounded` + 1 `complete finite domain`，零 `sorry`、零警告）；`#print axioms` 实测：`validateSourceSetMeta_schema_precedence`、`segmentValid_rejects_empty_dot_dotdot` 与 `knownFieldSets_disjoint` 零公理依赖，`logicalPathValid_structural_guards` 仅依赖 `[propext]`，`validateSourceSetMeta_ok_iff` 与 `segmentsValid_iff_forall` 仅依赖 `[propext, Quot.sound]`
- [x] `crates/lang-lsp/src/source_set_kernel_tests.rs` 与 `source_set::tests`、`cargo clippy -p lang-lsp --all-targets -- -D warnings`、`cargo fmt --check` 及本机 Kani 0.68.0 验证通过
- [ ] 接入 `parser-formal-f6.yml`（71 片 / 432 定理 / 206 harness），待 PR 远端主 CI 与 F6 双轨作业实跑验收后归档

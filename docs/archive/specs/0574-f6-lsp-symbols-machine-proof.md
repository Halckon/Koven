# SPEC-0574：F6 第七十二片 `lang-lsp/symbols` 声明命名空间去重、外层成员 Span 偏序与符号种类双射双轨证明

> **性质**：交付合同 · **状态**：done · **读取时机**：实施或验收 F6 第七十二片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | done |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 6 / `lang-lsp` 形式化验证 F6 第七十二片 |
| 前置 Spec | [SPEC-0573](0573-f6-lsp-source-set-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0573](0573-f6-lsp-source-set-machine-proof.md) 推进轨道 B，对 `crates/lang-lsp/src/symbols.rs` 的同 span 双命名空间声明去重、`find_member_item_span` 外层 span 严格偏序、`FrontSymbolKind → SymbolKind` 投影以及 `workspace/symbol` AST 回退过滤提取零堆分配共享纯内核 `crates/lang-lsp/src/symbols_kernel.rs`，补齐双轨机器证明（累计至 72 片 / 438 条 Lean 4 定理 / 209 个 Kani harness）。不改变任何现有 `documentSymbol` / `workspace/symbol` 输出。

### 1.1 证明对象与源码对应

- `should_replace_declaration`（`symbols_kernel.rs` ↔ `deduplicated_declarations`）：
  - **定理 1（`shouldReplaceDecl_iff`，`complete finite domain`）**：拒绝替换当且仅当已有声明位于 `Namespace.typeNs`（保证 `object` 保留成员树）。
- `map_symbol_kind`（`symbols_kernel.rs` ↔ `symbols.rs`）：
  - **定理 2（`mapSymbolKind_bijective`，`complete finite domain`）**：8 个建模符号种类上的双射性（单射）。
  - **定理 6（`mapSymbolKind_surjective`，`complete finite domain`）**：满射性。
- `should_replace_member_span`（`symbols_kernel.rs` ↔ `find_member_item_span`）：
  - **定理 3（`shouldReplaceMemberSpan_none`，`unbounded`）**：任意候选均替换 `none`。
  - **定理 4（`shouldReplaceMemberSpan_irrefl`，`unbounded`）**：非自反性。
  - **定理 5（`shouldReplaceMemberSpan_trans`，`unbounded`）**：传递性。

### 1.2 Kani 有界验证（直接生产 Rust 共享内核）

在 `crates/lang-lsp/src/symbols_kernel_kani.rs` 提供 3 个零堆分配 harness：
- `verify_lsp_symbols_dedup_prefers_type_namespace`
- `verify_lsp_symbols_member_span_strict_order_full_usize`
- `verify_lsp_symbols_kind_projection_and_fallback_filter`

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨 3 条定理为 `proved (model, unbounded)`、3 条定理为 `proved (model, complete finite domain)`；Kani 轨为 `validated (bounded Rust)`。
- 不引入任何外部 Cargo 依赖；Lean 4 工程 `formal/parser/f6_lsp_symbols/` 仅依赖 Lean 4 核心库（零 Mathlib）。
- 不修改任何 LSP 符号树或查询排序行为。

## 3. 验收清单

- [x] `formal/parser/f6_lsp_symbols/F6LspSymbols.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6LspSymbols.lean`（6 条定理：3 `unbounded` + 3 `complete finite domain`，零 `sorry`、零警告）；`#print axioms` 实测：`mapSymbolKind_bijective`、`shouldReplaceMemberSpan_none` 与 `mapSymbolKind_surjective` 零公理依赖，`shouldReplaceDecl_iff` 与 `shouldReplaceMemberSpan_irrefl` 仅依赖 `[propext]`，`shouldReplaceMemberSpan_trans` 仅依赖 `[propext, Quot.sound]`
- [x] `crates/lang-lsp/src/symbols_kernel_tests.rs` 与 `lang-lsp` 全量单测、`cargo clippy -p lang-lsp --all-targets -- -D warnings`、`cargo fmt --check` 及本机 Kani 0.68.0 验证通过
- [x] 已接入 `parser-formal-f6.yml` 并经 PR 远端主 CI 与 F6 双轨作业验收合入 `main@928cd465` 归档

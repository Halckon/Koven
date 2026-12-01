# SPEC-0566：F6 第六十四片 `declaration_index` 顶层普通函数准入、函数形态投影与签名终点短路解析双轨证明

> **性质**：交付合同 · **状态**：done · **读取时机**：实施或验收 F6 第六十四片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | done |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Declaration Index 形式化验证 F6 第六十四片 |
| 前置 Spec | [SPEC-0565](0565-f6-map-iteration-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

将 `crates/lang-frontend/src/declaration_index.rs` 中顶层普通函数的导出门禁、`FunctionForm → SignatureEndSource` 规范投影与严格短路签名终点偏移解析抽离至零分配共享纯内核 `crates/lang-frontend/src/declaration_index_kernel.rs`，由生产代码与 Kani harness 直接共享（累计 **64 片 / 390 条 Lean 4 定理 / 185 个 Kani harness**）。不改变任何声明索引视图或公开 Rust API。

### 1.1 证明对象与源码对应

共 6 条 Lean 4 定理（4 条 **无界 `Nat` 定理 `unbounded`** + 2 条 `complete finite domain`）：

1. **`formBody_implicitAbsent_is_absent`（`complete finite domain`）**：省略返回标注且无体时投影为 `.absent`。
2. **`formBody_implicitBlock_is_block`（`unbounded`）**：省略返回标注的块体精确保留任意块 ID。
3. **`formBody_explicit_preserves_body`（`unbounded`）**：显式返回形态原样保留其体来源。
4. **`signatureEnd_absent_and_expr_exact`（`unbounded`）**：无体与表达式体恒返回 `nodeEnd` / `pos`，与 `blockStart` 无关。
5. **`signatureEnd_block_uses_blockStart`（`unbounded`）**：块体恒委托 `blockStart id`，与 `nodeEnd` 无关。
6. **`exportOrdinaryFunction_exact`（`complete finite domain`）**：顶层普通函数导出当且仅当名称真实存在且无扩展接收者。

### 1.2 Kani 有界验证与单元测试覆盖

- **Kani（`declaration_index_kernel_kani.rs`，3 个零堆分配 harness）**：
  - `verify_resolve_signature_end_short_circuit_full_usize`：全 `usize` 符号域验证三分支偏移解析精确性及非块体绝不调用 `block_start`。
  - `verify_signature_end_source_all_function_forms`：用全部真实 `FunctionForm`（`ImplicitUnitAbsent`、`ImplicitUnitBlock` 及 `Explicit` 下的 `Absent`/`Block`/`Expression`）验证 `signature_end_source` 投影。
  - `verify_should_export_ordinary_function_exhaustive`：全布尔域验证顶层普通函数导出门禁。
- **Rust 单元测试（`declaration_index_kernel_tests.rs`）**：以 `panic!` 回调验证非块体短路与门禁真值表。

## 2. 证据账本

### 2.1 Lean 4 公理审计（`#print axioms` 实测）

```text
'F6DeclarationIndex.formBody_implicitAbsent_is_absent' does not depend on any axioms
'F6DeclarationIndex.formBody_implicitBlock_is_block' does not depend on any axioms
'F6DeclarationIndex.formBody_explicit_preserves_body' does not depend on any axioms
'F6DeclarationIndex.signatureEnd_absent_and_expr_exact' depends on axioms: [propext]
'F6DeclarationIndex.signatureEnd_block_uses_blockStart' does not depend on any axioms
'F6DeclarationIndex.exportOrdinaryFunction_exact' depends on axioms: [propext]
```

### 2.2 诚实边界声明

本片证明覆盖 `declaration_index_kernel.rs` 的纯形态投影、导出门禁与签名终点短路解析内核（Lean 4 证明 4 条无界定理与 2 条有限域定理，Kani 在生产 Rust 代码上验证）；`index_declarations` 的 `ParsedFile` 顶层遍历与参数向量构造由既有 Rust 测试覆盖，不声称容器遍历端到端 G4 证明。

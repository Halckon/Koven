# SPEC-0556：F6 第五十四片 `type_checking/range_extension` 与 `text_extension` 宿主授权绑定与文本签名矩阵双轨证明

> **性质**：交付合同 · **状态**：in-progress · **读取时机**：实施或验收 F6 第五十四片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 2 / Type Checking 形式化验证 F6 第五十四片 |
| 前置 Spec | [SPEC-0555](0555-f6-element-index-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

将 `crates/lang-frontend/src/type_checking/range_extension.rs` 与 `text_extension.rs` 中的宿主授权绑定门与四类受授权 `String` 标准扩展签名匹配抽离至零分配共享纯内核 `crates/lang-frontend/src/type_checking/extension_binding_kernel.rs`，完整保持短路求值语义（未授权或前置门槛不满足时绝不执行后续元素/区间比较），由生产代码与 Kani harness 直接共享（累计 **54 片 / 330 条 Lean 4 定理 / 155 个 Kani harness**）。不改变任何类型检查行为或公开 Rust API。

### 1.1 证明对象与源码对应

共 6 条 Lean 4 定理（2 条 `unbounded` + 4 条 `complete finite domain`）：

1. **`canBindRangeExtension_exact`（`complete finite domain`）**：范围扩展绑定成功当且仅当全部 5 项授权/模式/来源/元素/区间条件成立。
2. **`unauthorized_always_rejects`（`complete finite domain`）**：未授权时范围扩展与文本扩展绑定均恒拒绝。
3. **`canBindTextExtension_exact`（`complete finite domain`）**：文本扩展绑定成功当且仅当已授权且源码身份一致。
4. **`textExtensionSignature_rejects_other_result`（`unbounded`）**：对任意长度参数列表，返回类型为 `other` 时绝不匹配任何标准文本扩展。
5. **`textExtensionSignature_rejects_arity_ge_3`（`unbounded`）**：任意长度 `≥ 3` 的参数列表绝不匹配任何标准文本扩展。
6. **`textExtensionSignature_distinct_results`（`complete finite domain`）**：四类标准文本扩展的合法返回类型两两互斥（返回类型唯一决定扩展种类）。

### 1.2 Kani 有界验证（生产共享内核）

在 `crates/lang-frontend/src/type_checking/extension_binding_kernel_kani.rs` 中提供 3 个零堆分配 harness：

- `verify_range_extension_bind_gate_and_short_circuit_exhaustive`：全布尔域验证范围扩展绑定精确性与严格短路回调次数。
- `verify_text_extension_bind_gate_and_short_circuit_exhaustive`：全布尔域验证文本扩展绑定精确性与未授权短路。
- `verify_text_extension_signature_matches_len_3_exhaustive`：在长度 `<= 3` 的全部签名类型组合上穷举验证 4 类标准文本扩展的精确匹配与排斥律。

## 2. 证据账本

### 2.1 Lean 4 公理审计（`#print axioms` 实测）

```text
'F6ExtensionBinding.canBindRangeExtension_exact' depends on axioms: [propext]
'F6ExtensionBinding.unauthorized_always_rejects' depends on axioms: [propext]
'F6ExtensionBinding.canBindTextExtension_exact' depends on axioms: [propext]
'F6ExtensionBinding.textExtensionSignature_rejects_other_result' depends on axioms: [propext]
'F6ExtensionBinding.textExtensionSignature_rejects_arity_ge_3' depends on axioms: [propext]
'F6ExtensionBinding.textExtensionSignature_distinct_results' depends on axioms: [propext]
```

### 2.2 诚实边界声明

本片证明覆盖 `extension_binding_kernel.rs` 的纯授权门与签名匹配内核及对应 Lean 4 抽象模型（2 条无界列表定理 + 4 条完整有限域定理），以及 Kani 在生产 Rust 代码上的有界穷举验证；不声称对完整 Phase 2 声明解析或标准库加载的端到端 G4 证明。

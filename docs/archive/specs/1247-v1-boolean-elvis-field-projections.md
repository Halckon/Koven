# SPEC-1247：布尔逻辑与比较 Elvis 回退准入 Copyable 字段投影

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `boolean_fallback` 对字段投影操作数的准入规则时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-n03-batch14@2f42bb8d0`（`feature/v1-n03-batch15`） |
| 所属 Phase | 2、4、5 |
| 路线图 | [N03](../../roadmap/by-stage.md)、[L20](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 根因：`elvis/fallback.rs` 中 `boolean_fallback` 的 `scalar_operand_ok` 与 `bool_ok` 仅允许字面量与变量名，未复用 `copyable_construction_fallback` 准入纯 Copyable 字段投影，导致 `x ?: (!g.flag && g.k > 0)` 与 `x ?: if (g.k > 0) 10 else 20` 报 `UnsupportedNode`。
2. 修复：
   - `crates/lang-codegen/src/ssa/refine/elvis/fallback.rs`：在 `boolean_fallback` 的 `scalar_operand_ok` 与 `bool_ok` 中新增 `Expression::Member { .. } => super::position::copyable_construction_fallback(...)`。`elvis.rs` 保持 998 行不变，`fallback.rs` 为 838 行。
3. 回归测试（`crates/lang-cli/tests/native_cli/nullable_elvis_extended.rs`）：新增 `boolean_elvis_admits_copyable_field_projections_in_logic_and_comparisons_on_both_entries`。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli nullable_elvis` | **59/59 通过**（23.98s），含新增 `boolean_elvis_admits_copyable_field_projections_in_logic_and_comparisons_on_both_entries`。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（27.49s）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

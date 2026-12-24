# SPEC-1306：含浮点字段的 MoveOnly `value class` 满足 `Equatable` 上界

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `hashability.rs` 的 `supports_structural_capability` 对 MoveOnly 值类浮点字段 `Equatable` 准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-batch20@af56b9eb1` |
| 所属 Phase | 2、3、4 |
| 路线图 | [L1](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 根因：`hashability.rs` 的 `supports_structural_capability` 在 `PayloadContext::ValueClass` 下遇到 `Float`/`Double` 内建字段时仅检查 `*copyable_equality`，导致含 `String` 与浮点字段的 MoveOnly `value class`（如 `Metric(name: String, score: Double, ratio: Float, range: IntRange)`）虽在原生 lowering 中已支持逐字段等值比较，却在传给 `T: Equatable` 泛型函数时报 `L0161: type argument does not satisfy its Equatable bound`。
2. 实现：在 `crates/lang-frontend/src/type_checking/compilation_unit/hashability.rs` 中，将 `PayloadContext::ValueClass if floating(*builtin)` 分支放宽为 `*copyable_equality || capability == Capability::Equatable`（不放宽 `Hashable`）。
3. 回归测试（`crates/lang-cli/tests/native_cli/equality_capability.rs`）：新增 `move_only_value_class_with_floating_fields_satisfies_equatable_bound`，覆盖 `Metric(String, Double, Float, IntRange)` 的直接 `==` 与 `eq<T: Equatable>` 双入口校验。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli equality_capability` | **26/26 通过**（14.43s，含新增 `move_only_value_class_with_floating_fields_satisfies_equatable_bound`）。 |
| 文件行数门禁 | `wc -l`（改动 `.rs` 文件） | `hashability.rs` 759、`equality_capability.rs` 752（均 ≤ 1000）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

# SPEC-1293：封闭泛型 MoveOnly `value class` 满足 `Equatable` 上界

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `hashability.rs` 的 `supports_structural_capability` 对封闭泛型 MoveOnly 值类 `Equatable` 准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-batch20@b4d662196` |
| 所属 Phase | 2、3、4 |
| 路线图 | [L1](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 根因：`hashability.rs` 的 `supports_structural_capability` 在展开非空类型实参的 `UnitTypeKind::Nominal` 分支中无条件要求 `copyability(field) == Copyability::Copyable`，导致 `Box<String>`、`Box<String?>`、`Box<Box<String>>` 等封闭泛型 MoveOnly `value class` 虽已支持直接 `==`/`!=` 降低（`kovenc build` 实测 `Box("a") == Box("a")` / `Box("b")` 输出 `true,false`），却在传给 `T: Equatable` 泛型函数时报 `L0161: type argument does not satisfy its Equatable bound`。
2. 实现：在 `crates/lang-frontend/src/type_checking/compilation_unit/hashability.rs` 中，当 `capability == Capability::Equatable`、`context == PayloadContext::ValueClass`、`copyability(field) == Copyability::MoveOnly` 且目标为 `NominalKind::ValueClass` 时，放行进入既有 `WorkItem::Nominal` 实参代换与递归字段校验（不放宽 `Hashable` 或 `Unknown`/`Error` copyability）。
3. 回归测试（`crates/lang-cli/tests/native_cli/equality_capability.rs`）：新增 `closed_generic_move_only_value_class_satisfies_equatable_bound`，覆盖 `Box<String>`、`Box<String?>` 与 `Box<Box<String>>` 的 `eq<T: Equatable>` 双入口校验。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli equality_capability` | **27/27 通过**（17.69s，含新增 `closed_generic_move_only_value_class_satisfies_equatable_bound`）。 |
| 文件行数门禁 | `wc -l`（改动 `.rs` 文件） | `hashability.rs` 763、`equality_capability.rs` 781（均 ≤ 1000）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

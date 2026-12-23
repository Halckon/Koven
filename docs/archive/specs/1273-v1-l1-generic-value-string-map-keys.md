# SPEC-1273：L1 闭合 `MoveOnly` 泛型值类 `String` Map 键

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护闭合泛型 `value class` 的 `Hashable` 与 Map 键准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@b51280838` |
| 代码提交 | `6b2655ff0` |
| 所属 Phase | 2、4、5 |
| 路线图 | [L1](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md)、[Guide 12](../../guide/12-collections-destructuring.md) |

## 范围

1. 在 `crates/lang-frontend/src/type_checking/compilation_unit/hashability.rs` 的 `WorkItem::Nominal` 派发（第 624 行）中，将 `copyability(field) != Copyability::Copyable` 限制收窄为 `context == PayloadContext::Enum && ...`，放行已闭合 `MoveOnly` 泛型 `value class` 的 `String` 字段载荷（`Key<String>`、`Wrap<String>` 及含其字段的 `Outer(val key: Key<String>, val label: String)`），复用现有后端 `StringOwner` + `Aggregate` 结构键哈希与字节等值路径。`Float`、`Double`、`Int?`、开放 `Key<T>` 与泛型枚举边界保持 `L0161` 拒绝。
2. 更新 `crates/lang-frontend/tests/type_map/generic_value_keys.rs`，将 `Key<String>` 与 `Outer(val key: Key<String>, val label: String)` 从拒绝断言迁至新增正例 `concrete_generic_move_only_value_keys_with_string_satisfy_hashable_admission`。
3. 在 `crates/lang-cli/tests/native_cli/structural_map_keys.rs` 新增 `concrete_generic_value_keys_with_string_payloads_work_on_both_entries`，覆盖 `put`、覆写、`get`、未命中、`remove`（经 `val removed = table.remove(...)`）及复合 `Outer` 键（单文件与项目双入口）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 前端类型测试 | `cargo test -p lang-frontend --test type_map` | **55/55 通过**（0.05s，含新增正例与保留的 `Double`/`Int?`/`Key<T>`/枚举拒绝断言）。 |
| 原生双入口执行 | `cargo test -p lang-cli --test native_cli structural_map_keys` | **14/14 通过**（5.16s，含新增 `concrete_generic_value_keys_with_string_payloads_work_on_both_entries`）。 |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-cli --tests -- -D warnings` | **0 警告通过**（25.08s）；`hashability.rs` 652 行、`generic_value_keys.rs` 295 行、`structural_map_keys.rs` 436 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。探测中另发现 `println("${table.remove(Wrap("beta".clone())) ?: -1}")`（插值内直接写带临时 `MoveOnly` 键的 `remove` Elvis）触发 `UnsupportedNode`，已单独记录，不影响 `val removed = table.remove(...)`。未运行全仓测试或远端 Linux CI / ASan / LSan。

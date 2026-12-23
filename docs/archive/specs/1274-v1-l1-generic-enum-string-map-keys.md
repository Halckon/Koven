# SPEC-1274：L1 闭合泛型枚举 `String` Map 键

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护闭合泛型 `enum class` 的 `Hashable` 与 Map 键准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@b51280838` |
| 代码提交 | `2b8e78a8f` |
| 所属 Phase | 2、4、5 |
| 路线图 | [L1](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md)、[Guide 12](../../guide/12-collections-destructuring.md) |

## 范围

1. 在 `crates/lang-frontend/src/type_checking/compilation_unit/hashability.rs` 中，放行根位置闭合泛型 `enum class` 在 `Capability::Hashable` 下的 `String` 载荷（复用既有 `TaggedUnion` + `StringOwner` 哈希与字节等值路径）；`Float`、`Double`、`Int?`、开放 `Key<T>` 与非根嵌套泛型枚举保持 `L0161` 拒绝。
2. 更新 `crates/lang-frontend/tests/type_map/generic_enum_keys.rs`，将 `Key<String>` 从拒绝断言迁至新增正例 `concrete_generic_enum_keys_with_string_payload_satisfy_hashable_admission`。
3. 在 `crates/lang-cli/tests/native_cli/structural_map_keys.rs` 新增 `concrete_generic_enum_keys_with_string_payloads_work_on_both_entries`，覆盖 `put`、覆写、`Empty` 变体、`get`、未命中与 `remove`（单文件与项目双入口）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 前端类型测试 | `cargo test -p lang-frontend --test type_map` | **56/56 通过**（0.07s，含新增正例与保留的 `Float`/嵌套/开放拒绝断言）。 |
| 原生双入口执行 | `cargo test -p lang-cli --test native_cli structural_map_keys` | **15/15 通过**（8.05s，含新增 `concrete_generic_enum_keys_with_string_payloads_work_on_both_entries`）。 |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-cli --tests -- -D warnings` | **0 警告通过**（35.43s）；`hashability.rs` 661 行、`generic_enum_keys.rs` 229 行、`structural_map_keys.rs` 459 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

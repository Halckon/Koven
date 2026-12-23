# SPEC-1280：闭合泛型根枚举直含 `IntRange`/`LongRange` 载荷 Map 键

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `Hashable` 结构化准入与泛型枚举 `Map` 键（直含 `IntRange`/`LongRange` 载荷）时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@b51280838` |
| 代码提交 | `821ba66fa` |
| 所属 Phase | 3、4、5 |
| 路线图 | [L1](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md)、[Guide 12](../../guide/12-collections-destructuring.md) |

## 范围

1. 在 `crates/lang-frontend/src/type_checking/compilation_unit/hashability.rs` 的 `supports_structural_capability`（闭合泛型根枚举 `Capability::Hashable` 分支）中，除 `BuiltinType::String` 与非泛型 `value class` 载荷外，放通直含的 `BuiltinType::IntRange` 与 `BuiltinType::LongRange` 载荷。
2. 在 `crates/lang-cli/tests/native_cli/structural_map_keys.rs` 新增 `concrete_generic_range_map_keys_work_on_both_entries`，覆盖 `value class BoxedKey<IntRange>` 与 `enum class RangeKey<LongRange>`（含 `1L..4L` 与 `1L..<5L` 等价键替换、空变体与未命中查找）在单文件与项目双入口下的行为。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `cargo test -p lang-cli --test native_cli concrete_generic_range_map_keys_work_on_both_entries` | **1/1 通过**（1.96s，单文件与项目双入口）。 |
| 单文件行数约束 | `wc -l` 核验所有改动 Rust 文件 | 全部 ≤ 1000 行（`hashability.rs` 687、`structural_map_keys.rs` 647）。 |

本机 macOS arm64、LLVM 21.1.8。未运行本批 `cargo clippy`（将于本轮末统一跑）、全仓 `cargo test` 或远端 Linux CI / ASan / LSan。

# SPEC-1289：L20 `MutableMap.remove` Elvis 汇合与插值

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `MutableMap.remove(k) ?: fallback` 的值绑定与字符串插值时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@b51280838` |
| 代码提交 | `b4f698a73` |
| 所属 Phase | 3、4、5 |
| 路线图 | [L20](../../roadmap/by-stage.md)、[N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md)、[Guide 12](../../guide/12-collections-destructuring.md) |

## 范围

1. 在 `crates/lang-codegen/src/ssa/refine/elvis/position.rs` 新增 `map_lookup_or_remove`，统一提取 `map_get` 与 `map_remove` 的 `(expression, value_type, result_type)`。
2. 在 `crates/lang-codegen/src/ssa/refine/elvis.rs` 的 `copyable_value_join` 中复用 `map_lookup_or_remove`（保持 `elvis.rs` 996 行 ≤ 1000 行），使 `MutableMap.remove(k) ?: fallback` 在局部 `val` 绑定与字符串插值中均支持 `Int`、`String` 与闭合泛型值类 `Wrap<String>` 键。
3. 在 `crates/lang-cli/tests/native_cli/structural_map_keys.rs` 新增 `map_remove_elvis_works_in_val_and_interpolation_on_both_entries`（单文件与项目双入口，覆盖命中与未命中）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `cargo test -p lang-cli --test native_cli structural_map_keys` | **16/16 通过**（6.09s，含新增 `map_remove_elvis_works_in_val_and_interpolation_on_both_entries`）。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（38.73s）；`elvis.rs` 996 行、`elvis/position.rs` 934 行、`structural_map_keys.rs` 486 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

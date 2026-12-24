# SPEC-1293：`inout MutableMap` 只读操作与下标写入

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `inout MutableMap` 的 `.size`、`.contains` / `in` / `!in`、`.get` / `m[k] ?: ...` 及下标写入 `m[k] = v` 时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@b51280838` |
| 代码提交 | `f0d0caa00` |
| 所属 Phase | 3、4、5 |
| 路线图 | [L20](../../roadmap/by-stage.md)、[N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md)、[Guide 12](../../guide/12-collections-destructuring.md) |

## 范围

1. 在 `crates/lang-codegen/src/ssa/refine/subset/map.rs` 的 `named_map_owner` 中，当 `allow_borrow` 为 `true` 时放通 `ParameterMode::Inout` 的具名 `MutableMap` 绑定（`map_consume` 仍显式要求 `parameter_mode(root).is_none()`，不受影响）。
2. 在 `crates/lang-codegen/src/ssa/verify_ownership/root_exchange.rs` 的 `integer::map` 模块新增 `read_owner_type`，使 `Operation::MapSize`、`Operation::MapContains` 与 `Operation::MapGet` 除 `Value` 与 `LoanKind::Shared` 外也接受 `LoanKind::Exclusive`（`inout` 参数贷款）；`aliases.rs` 的 `check_map_read_owner` 已允许任意活跃贷款。
3. 在 `crates/lang-cli/tests/native_cli/structural_map_keys.rs` 新增 `inout_mutable_map_read_ops_and_subscript_write_work_on_both_entries`，覆盖 `inout MutableMap<Int, Int>` 与 `inout MutableMap<String, Int>` 的 `.size`、`.contains` / `in` / `!in`、`.get` / `m[k] ?: fallback` 与 `m[k] = v` 下标写入（单文件与项目双入口）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `cargo test -p lang-cli --test native_cli structural_map_keys` | **20/20 通过**（9.75s，含新增 `inout_mutable_map_read_ops_and_subscript_write_work_on_both_entries`）。 |
| 单文件行数约束 | `wc -l` 核验所有改动 Rust 文件 | 全部 ≤ 1000 行（`subset/map.rs` 889、`root_exchange.rs` 974、`structural_map_keys.rs` 619）。 |

本机 macOS arm64、LLVM 21.1.8。未运行本批 `cargo clippy`（将于本轮末统一跑）、全仓 `cargo test` 或远端 Linux CI / ASan / LSan。

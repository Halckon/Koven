# SPEC-1121：嵌套标量 Elvis 链中的具名 Map 查询、安全调用与字段投影

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护嵌套标量 Elvis 链中的条件查询与安全读取时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `main@aaefbdff1`，接续 SPEC-1120 (`4938543ae`) |
| 所属 Phase | 4、5 |
| 路线图 | [N03](../../roadmap/by-stage.md)、[L20](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md)、[Guide 12](../../guide/12-collections-destructuring.md) |

## 范围

在 `ssa::refine::elvis::position::nested_scalar_source` 中，将同型标量嵌套 Elvis 链内层左侧来源从 `container_get_or_null` 与受检整数运算扩展到：
1. 具名 `Map` / `MutableMap` 根的查询（`primary[k] ?: secondary[k] ?: fallback`）
2. 具名可空接收者的安全字段读取（`a?.score ?: b?.score ?: fallback`）
3. 具名可空接收者且实参为空或纯标量读取的安全方法调用（`a?.bonus(1) ?: b?.bonus(2) ?: fallback`）
4. 具名接收者的 Copyable 可空字段投影（`first.opt ?: second.opt ?: fallback`）

复用 Phase 3 已有的 Copyable 嵌套 Elvis 分支出口清理（`elvis_branch_cleanup`）与 Phase 4 的 `copyable_elvis_join`，确保外层命中时跳过内层求值并按序析构被跳过的局部所有者。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| SSA 路由与降级 | `lang-codegen` 的 [map_lookup_elvis](../../../crates/lang-codegen/src/ssa/refine_subset_tests/routing/map_lookup_elvis.rs) | 3 项通过，验证嵌套 Map、安全成员、安全调用与值类字段 Elvis 链全部通过 Refine 路由与 SSA 验证。 |
| 原生双入口、短路与析构顺序 | `native_cli` 的 `nullable_elvis`（含 [nullable_elvis_extended](../../../crates/lang-cli/tests/native_cli/nullable_elvis_extended.rs)） | 38 项通过，单文件与项目双入口核对 Map 零值保留、`deinit` 跟踪局部可空类在被跳过分支按序析构、安全调用短路及字段投影链；既有边界测试全部保持通过。 |
| 格式与静态检查 | `cargo fmt --check`、`cargo clippy --locked --offline -p lang-codegen -p lang-cli --lib --tests -- -D warnings` | 0 警告通过；全部修改文件 ≤ 1000 行（`position.rs` 522 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或 Linux ASan/LSan 门禁。

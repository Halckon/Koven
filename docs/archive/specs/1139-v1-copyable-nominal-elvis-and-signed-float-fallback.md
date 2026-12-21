# SPEC-1139：Copyable 值类/枚举局部与直返参数 Elvis 及带符号浮点回退

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 Copyable 非标量可空局部/直返参数 Elvis 与浮点负字面量回退时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `main@aaefbdff1`，接续 SPEC-1118..1119 |
| 所属 Phase | 4、5 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md)、[Guide 11](../../guide/11-copyability-layout-construction.md) |

## 范围

在 `ssa::refine::elvis::copyable_value_join` 中：
1. 将可空局部槽位（`val`/`var`）与直接返回形参（表达式体或函数块末尾 `return`）的 Elvis 准入从标量扩展到具备内联可空表示的 Copyable `value class` 与 Copyable `enum class`（如 `Point?`、`Code?`），保持非直返形参位置的既有边界测试不变，且不放开无内联可空表示的 `IntRange?` 局部/形参。
2. 允许带符号浮点字面量（`+`/`-` 前缀的 `Float` / `Double` 字面量，如 `-1.5`、`-0.5f`）作为 Copyable 标量 Elvis 的右侧回退（含直返形参、`getOrNull`、局部与调用临时值）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| SSA 路由与降级 | `lang-codegen` 的 [map_lookup_elvis](../../../crates/lang-codegen/src/ssa/refine_subset_tests/routing/map_lookup_elvis.rs) | 2 项通过，验证 `Point?` 直返形参、`Code?` 局部、`Double? ?: -1.5` 与 `Float? ?: -0.5f` 均走 Refine 路由并生成合法 SSA。 |
| 原生双入口与惰性求值 | `native_cli` 的 `nullable_elvis`（含新增 [nullable_elvis_extended](../../../crates/lang-cli/tests/native_cli/nullable_elvis_extended.rs)） | 37 项通过，单文件与项目双入口核对值类/枚举局部与直返形参的短路求值、零值保留及带符号浮点回退，原有参数位置与未证明副作用边界测试保持通过。 |
| 格式与静态检查 | `cargo fmt --check`、`cargo clippy --locked --offline -p lang-codegen -p lang-cli --lib --tests -- -D warnings` | 0 警告通过；全部修改文件 ≤ 1000 行（`elvis.rs` 984 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或 Linux ASan/LSan 门禁。

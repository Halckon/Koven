# SPEC-1124：构造器实参 null 字面量的期望可空类型传播

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护值类/普通类/枚举/Box 构造器接收可空字段 `null` 实参的 SSA 降级时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `main@aaefbdff1`，接续 SPEC-1123 (`aa9617ef8`) |
| 所属 Phase | 4、5 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md)、[Guide 11](../../guide/11-copyability-layout-construction.md) |

## 范围

1. 在 `ssa::refine::build::aggregate_value` 新增 `Builder::with_expected_nullable`，用于在表达式降级期间临时设置并恢复 `self.expected_nullable`。
2. 在值类构造（`build::value::value_construction`）、普通类构造与 `Box` 构造（`build::aggregate_value::construction` / `box_construction`）以及枚举构造（`build::tagged::enum_construction`）中，为每个字段实参的降级传播对应字段的期望可空 SSA 类型，修复 `Outer(null)`、`Holder(null, null)`、`Opt.Some(null, null)` 与 `Box(Outer(null))` 等位置将 `null` 字面量降级失败（`InvalidModel`）的缺口。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| SSA 路由与降级 | `lang-codegen` 的 [nullable_when](../../../crates/lang-codegen/src/ssa/refine_subset_tests/nullable_when.rs) | 14 项通过，验证值类、普通类、MoveOnly 枚举与 `Box` 构造器接收 `null` 字面量实参均经 Refine 路由并通过 SSA 验证。 |
| 原生双入口执行 | `native_cli` 的 [safe_member](../../../crates/lang-cli/tests/native_cli/safe_member.rs) | 23 项通过，单文件与项目双入口验证 `Outer(null)`、`Holder(null, null)`、`Opt.Some(null, null)`、`Box(Outer(null))` 及后续安全成员/Elvis 链路。 |
| 格式与静态检查 | `cargo fmt`、`cargo clippy --locked --offline -p lang-codegen -p lang-cli --lib --tests -- -D warnings` | 0 警告通过；全部修改文件 ≤ 1000 行（`build/aggregate_value.rs` 541 行、`build/value.rs` 931 行、`build/tagged.rs` 984 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或 Linux ASan/LSan 门禁。

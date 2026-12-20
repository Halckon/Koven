# SPEC-1123：Copyable 值类形参的安全成员访问（`p?.field`）

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护可空与非空 Copyable `value class` 形参（`borrow`/`own`/`inout`）的安全成员访问与链式 `?.` 时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `main@aaefbdff1`，接续 SPEC-1122 (`e3fc2c8fc`) |
| 所属 Phase | 4、5 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md) |

## 范围

1. 在 `ssa::refine::subset::safe_member` 中放行 Copyable `value class?` 与非空 `value class` 的具名形参（`Borrow`、`Value`/`own`、`Inout`），补齐原先仅接受普通 `class` 借用形参（`borrowed_nullable_class_inner`）导致的 `p: Point?` 形参 `p?.x`、`o?.inner?.x` 与 `p?.x ?: -1` 缺口。
2. 在 `ssa::refine::build::safe_member::named_safe_receiver` 中，对非空共享借用继续零拷贝复用原借用槽位，对可空或 `inout` Copyable 值类形参经 `copyable_read` 读取值后走既有 `NullBranch` / `SharedFieldLoan` 汇合路径。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| SSA 路由与降级 | `lang-codegen` 的 [nullable_when](../../../crates/lang-codegen/src/ssa/refine_subset_tests/nullable_when.rs)（`copyable_value_class_parameter_safe_member_routes_through_refine`） | 13 项通过，覆盖 `borrow`/`own`/`inout` 可空 `Point?`、链式 `Outer?`、`p?.x ?: -1`、`inout` 重赋值后再读以及非空 `inout Point` 的 `?.`。 |
| 原生双入口执行 | `native_cli` 的 [safe_member](../../../crates/lang-cli/tests/native_cli/safe_member.rs) | 22 项全部通过（含新增 `copyable_value_class_parameter_safe_member_runs_on_both_entries` 单文件与项目双入口验证）。 |
| 格式与静态检查 | `cargo fmt --check`、`cargo clippy --locked --offline -p lang-codegen -p lang-cli --lib --tests -- -D warnings` | 0 警告通过；全部修改文件 ≤ 1000 行（`safe_member.rs` 718 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或 Linux ASan/LSan 门禁。

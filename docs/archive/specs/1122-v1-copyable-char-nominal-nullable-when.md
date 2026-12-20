# SPEC-1122：可空 Char 与 Copyable 值类/枚举的 null/else when 窄化

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护可空 Copyable 主体的 `when (x) { null -> ...; else -> ... }` 与非空分支窄化读取时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `main@aaefbdff1`，接续 SPEC-1121 (`045aa5b31`) |
| 所属 Phase | 4、5 |
| 路线图 | [N02](../../roadmap/by-stage.md) |
| 规范 | [Guide 08](../../guide/08-class-family-members.md)、[Guide 09](../../guide/09-nullability-errors.md) |

## 范围

1. 在 `ssa::refine::nullable_when::source` 中将 `copyable_scalar` 两分支 `null`/`else` 可空 `when` 准入从 `Boolean`/整数/浮点扩展到 `Char?`、Copyable `value class?`（如 `Point?`）与 Copyable `enum class?`（如 `Code?`）。
2. 修复 `ssa::refine::build::value` 中 Copyable `value class` 字段投影在 `non_null_use` 存在时误复用外层可空 `Borrow` 形参借用槽位的问题，确保读取经由 `narrowed_value` 取得非空值类载荷。
3. 在 `ssa::refine::subset::tagged` 与 `ssa::refine::build::tagged`（并抽取 `narrowed_or_copyable_read` 与 `copyable_read` 至 `copyable_narrowing.rs`）中支持非空分支内对窄化 Copyable 枚举的嵌套 `when` 与 `is Case` 载荷字段读取。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| SSA 路由与降级 | `lang-codegen` 的 [nullable_when](../../../crates/lang-codegen/src/ssa/refine_subset_tests/nullable_when.rs) | 12 项通过，验证 `Char?`、`Point?`（含非空分支字段求和）与 `Code?`（含非空分支嵌套枚举 `when` 与载荷读取）全部经 Refine 路由并通过 SSA 验证。 |
| 原生双入口执行 | `native_cli` 的 [nullable_when_copyable](../../../crates/lang-cli/tests/native_cli/nullable_when_copyable.rs)（并回归 `nullable_subject_join` 非泄漏项 16/16） | 单文件与项目双入口均通过（注：`nullable_string_when_releases_dynamic_values_on_both_entries` 因沙箱 `/usr/bin/leaks` 无 task port 权限未在当前环境执行）。 |
| 格式与静态检查 | `cargo fmt --check`、`cargo clippy --locked --offline -p lang-codegen -p lang-cli --lib --tests -- -D warnings` | 0 警告通过；全部修改文件 ≤ 1000 行（`build/tagged.rs` 984 行，`native_cli.rs` 993 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或 Linux ASan/LSan 门禁。

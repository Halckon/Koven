# SPEC-1191：Copyable 标量 `?.toString()` 安全调用 lowering

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `ssa::refine` 中安全调用与内建 `Display`（`toString`）分派时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@d44eb19cd`（`feature/v1-n03-batch8`，接续 SPEC-1190） |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md) |

## 范围

1. 在 `crates/lang-codegen/src/ssa/refine/subset/expression.rs` 中让 `Expression::Call` 的安全成员调用（`safe: true`）跳过非安全的 `builtin_display_call` 快捷准入，统一交由 `subset::safe_call` 处理（与 `build::expression` 的分派保持一致）。
2. 在 `crates/lang-codegen/src/ssa/refine/subset/safe_call.rs` 与 `crates/lang-codegen/src/ssa/refine/build/safe_call.rs` 中支持无参非 `String` 标量内建 `toString()` 安全调用（`Int?`、`Long?`、`Boolean?`、`Char?`、整数/浮点及非空标量 receiver）：非空 receiver 直接执行 `ROp::StringFromScalar` 并经 `wrap_safe_result` 包装为 `String?`；可空 receiver 经 `NullBranch` 分流，在 `present` 块读取 `view` 后调用 `ROp::StringFromScalar` 并包装，`absent` 块交付 `null`，汇合后清理 `CallReturn` 与 receiver 析构点。
3. 在 `crates/lang-cli/tests/native_cli/elvis_value_delivery.rs` 新增 `safe_scalar_to_string_lowers_nullable_and_non_null_receivers`，覆盖 `Int?`、`Long?`、`Boolean?`、`Char?`（含 Elvis、直接返回 `String?` 与可空局部绑定）以及非空 `Int` 的 `?.toString()`。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口回归 | `cargo test -p lang-cli --test native_cli elvis_value_delivery::` | **6/6 通过**（5.19s），含新增 `safe_scalar_to_string_lowers_nullable_and_non_null_receivers`。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（57.05s）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

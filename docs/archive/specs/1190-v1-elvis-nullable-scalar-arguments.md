# SPEC-1190：Elvis 左侧直接调用支持可空 Copyable 标量形参与实参

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `ssa::refine::elvis` 中直接调用作 Elvis 左侧的标量实参准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@d44eb19cd`（`feature/v1-n03-batch8`，接续 SPEC-1189） |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md) |

## 范围

1. 在 `crates/lang-codegen/src/ssa/refine/elvis/position.rs` 中承接从 `elvis.rs` 迁出的 `scalar_call_arguments`（`elvis.rs` 降至 932 行、`position.rs` 669 行，均 ≤ 1000 行），同时允许形参类型为 `Nullable(inner)`（`inner` 为 Copyable 标量：`Boolean`、`Char`、整数或浮点）并接受同型可空、非空内层或 `Nothing`（`null`）实参。
2. 在 `crates/lang-cli/tests/native_cli/elvis_value_delivery.rs` 新增 `elvis_direct_call_accepts_nullable_copyable_scalar_arguments`，覆盖 `Int?`、`Long?`、`Char?`、`Boolean?` 在字面量、可空局部与 `null` 实参下的 Elvis 汇合。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口回归 | `cargo test -p lang-cli --test native_cli elvis_value_delivery::` | **5/5 通过**（3.80s），含新增 `elvis_direct_call_accepts_nullable_copyable_scalar_arguments`。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（38.55s）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

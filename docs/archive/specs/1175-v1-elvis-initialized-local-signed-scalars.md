# SPEC-1175：已初始化可空标量局部 Elvis 扩展至全部整数与浮点负字面量回退

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护已初始化可空标量局部变量与可空标量参数 Elvis 的带符号字面量回退准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-1145-batch@ec68b3669`（接续 SPEC-1147） |
| 所属 Phase | 4、5 |
| 路线图 | [N03](../../roadmap/by-stage.md)、[L20](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md) |

## 范围

1. 在 `ssa/refine/elvis.rs` 中将已初始化可空局部变量的带符号字面量回退准入从仅 `BuiltinType::Int` 扩展到全部整数（配 `signed_integer_literal`）与浮点标量（配 `signed_float_literal`），文件保持 989 行（≤ 1000 行）。
2. 在 `nullable_elvis.rs` 中补充已初始化局部可空标量与可空标量参数（`Int?`/`Long?`/`Double?`/`Float?`）的带符号字面量回退双入口原生回归测试。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `native_cli` 的 [nullable_elvis](../../../crates/lang-cli/tests/native_cli/nullable_elvis.rs) | 新增 `initialized_local_nullable_scalars_accept_signed_literal_fallbacks` 与 `nullable_scalar_parameter_elvis_accepts_signed_literal_fallbacks` 双入口通过。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | 0 警告通过；`elvis.rs` 989 行、`nullable_elvis.rs` 972 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或 Linux ASan/LSan 门禁。

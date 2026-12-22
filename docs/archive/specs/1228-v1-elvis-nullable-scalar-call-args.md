# SPEC-1228：Elvis `scalar_call_arguments` 准入可空标量形参

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 Elvis 连接表达式左侧/右侧调用的纯标量实参准入（`scalar_call_arguments`）时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@18935c3de`（`feature/v1-n03-batch12`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 根因：`fun renderOpt(x: Int?): String? = x?.toString()` 等接受可空标量形参的函数，在 `renderOpt(1) ?: "none"`、`renderOpt(null) ?: "none"` 或 `renderOpt(x) ?: "none"` 中进入 `owned_call_temporary_join` 时，`scalar_call_arguments` 仅接受非空 `UnitTypeKind::Builtin` 标量形参，且要求实参与形参类型完全相等（未允许 `T -> T?` 隐式提升或 `Nothing?` `null` 字面量），导致返回 `UnsupportedNode`。
2. 修复（`crates/lang-codegen/src/ssa/refine/elvis.rs`）：
   - 在 `scalar_call_arguments` 中支持 `UnitTypeKind::Nullable(inner)` 且 `inner` 为可拷贝标量内建类型（`Boolean` / `Char` / 整数 / 浮点）的形参。
   - 允许实参类型为形参本身（`T?`）、内层标量（`T`）或仅空类型（`is_null_only(inputs, actual_ty)`，即 `null` 字面量）。
3. 回归测试（`crates/lang-cli/tests/native_cli/nullable_elvis_extended.rs`）：新增 `owned_call_elvis_accepts_nullable_scalar_arguments_on_both_entries`，覆盖字面量、`null`、可空变量、`Boolean?` 以及右侧同样带可空标量形参的回退调用。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli nullable_elvis` | **41/41 通过**（26.54s），含新增 `owned_call_elvis_accepts_nullable_scalar_arguments_on_both_entries`。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（38.85s）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

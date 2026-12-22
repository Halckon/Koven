# SPEC-1193：字符串插值操作数内支持 owned `String` Elvis

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `ssa::refine::elvis` 位置准入与字符串插值 lowering 时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@d44eb19cd`（`feature/v1-n03-batch8`，接续 SPEC-1192） |
| 提交 | `789349bae` |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md) |

## 范围

1. 在 `crates/lang-codegen/src/ssa/refine/elvis/position.rs` 新增 `interpolation_operand` 辅助函数，并在 `statement_value`（`val` 初始化 / `return`）和 `call_argument` 中准入位于纯文本前缀之后的内建 `String` 格式化插值操作数内的 owned `String` Elvis（如 `"${intOpt(7) ?: "x"}"`）。
2. 复用 `build/interpolation.rs` 既有的 `append_display_operand` 与 `finish_expression` 清理路径，不改变 `build` 侧实现。
3. 在 `crates/lang-cli/tests/native_cli/elvis_value_delivery.rs` 新增 `interpolation_operand_accepts_owned_string_elvis`。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口回归 | `cargo test -p lang-cli --test native_cli elvis_value_delivery::` | **8/8 通过**（4.62s），含新增 `interpolation_operand_accepts_owned_string_elvis`。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（41.04s）。 |
| 行数检查 | `wc -l`（改动 Rust 文件） | `elvis/position.rs` 715 行、`elvis_value_delivery.rs` 348 行（全部 ≤ 1000）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

## 后续边界

- 仍保留的边界：`cloneOpt(a) ?: "x"`（Elvis 左侧普通调用传入 `String?` 局部实参）受 `owned_call_temporary_join` 的 `scalar_call_arguments` 约束限制。

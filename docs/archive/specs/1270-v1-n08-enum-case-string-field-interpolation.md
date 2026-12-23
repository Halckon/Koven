# SPEC-1270：N08 具名 `EnumCase`（含 `Result`）`String` 字段直接插值

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `when` 活动 `Result` / 枚举分支内 `String` 字段的字符串插值时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@b51280838` |
| 代码提交 | `a16c35311` |
| 所属 Phase | 3、4、5 |
| 路线图 | [N08](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md) |

## 范围

1. 在 `crates/lang-codegen/src/ssa/refine/build/interpolation.rs` 的 `append_display_operand` 中，识别 `target == UnitDisplayTarget::Builtin(BuiltinType::String)` 且 `interpolation_operand_completes == Some(true)` 的具名 `EnumCase` 字段投影（如 `r.error`、`r.success`、`m.text`），复用既有 `borrowed_string_field_loan`（经 `named_tagged_payload_loan`）以共享借用读入 `StringAppend`，避免误落入值读取导致 `InvalidModel`。
2. 在 `crates/lang-cli/tests/native_cli/propagation_operands.rs` 新增 `result_and_enum_string_field_interpolation_on_both_entries`，覆盖 `Result<Int, String>` 的 `r.error`（含连续两次插值复用）、`Result<String, Int>` 的 `r.success` 与普通枚举 `Msg.Info.text`（单文件与项目双入口）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `cargo test -p lang-cli --test native_cli propagation_operands` | **14/14 通过**（25.57s，含新增 `result_and_enum_string_field_interpolation_on_both_entries`）。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（29.61s）；`interpolation.rs` 403 行、`propagation_operands.rs` 580 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

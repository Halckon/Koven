# SPEC-1196：可空与非空整数安全一元内建操作（`?.toLong()` / `?.inv()` / `?.toByteOrNull()`）

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护安全调用（`?.`）在闭合整数内建一元操作上的类型检查、SSA 降级与 Elvis 汇合时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@e136763fd`（`feature/v1-1175-batch`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 前端事实与校验（`crates/lang-frontend/src/type_checking/compilation_unit/bodies/integer.rs`、`checker/integer.rs`）：为 `UnitIntegerOperationDescriptor` 增加 `safe: bool`（默认 `false`，链式 `.with_safe(safe)`），允许 `safe == true` 下的 `Invert`、`CheckedConvert`、`ConvertOrNull`（拒绝 `CheckedArithmetic`），解包 `effective_receiver_ty`，并将结果类型包装为 `Nullable(target_type)`。
2. SSA 子集与 Elvis 识别（`crates/lang-codegen/src/ssa/closure.rs`、`refine/subset/scalar_text.rs`、`refine/elvis.rs`、`refine/elvis/position.rs`）：为 `intrinsic_call_matches` 增加 `safe: bool` 参数，在 `integer_operation` 与 Elvis 判定中将 `op.safe()` 视为可空结果来源，同时以 `!descriptor.safe()` 保护 `code_point_matches`。
3. SSA 构建与模块拆分（`crates/lang-codegen/src/ssa/refine/build/scalar_text.rs`、`build/scalar_text/integer.rs`）：将安全整数操作、`emit_unary_integer_op` 及 `nullable_checked_integer_operation` 拆分为子模块 `scalar_text/integer.rs`（206 行），`scalar_text.rs` 降至 903 行（均 ≤ 1000 行）；可空接收者走 `NullBranch` + `NullableTake` + 一元操作 + `Alias`（本已可空如 `ConvertOrNull`）或 `NullableWrap`；非空接收者安全调用直接执行一元操作并按需包装。
4. 回归与诊断测试：在 `crates/lang-cli/tests/native_cli/elvis_value_delivery.rs` 新增 `safe_unary_integer_operations_support_nullable_and_non_null_receivers`（覆盖 `x?.toLong() ?: -1L`、`x?.inv() ?: 0`、`x?.toByteOrNull()` 链式 `b?.toInt() ?: -1` 及非空 `n?.toLong() ?: -1L`）；同步更新 `crates/lang-cli/tests/check_cli.rs` 的 `safe_call_missing_builtin_member_reports_l0080_instead_of_l0165`，将 `x?.toLong() ?: -1L` 的断言从 `L0165` 更新为检查通过（exit 0）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli elvis_value_delivery::` | **6/6 通过**（4.00s），含新增 `safe_unary_integer_operations_support_nullable_and_non_null_receivers`。 |
| CLI 诊断回归 | `cargo test -p lang-cli --test check_cli safe_call_missing_builtin_member_reports_l0080_instead_of_l0165` | **1/1 通过**（1.44s）。 |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（1m 44s）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

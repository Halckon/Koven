# SPEC-1192：`String?.clone()` 与非空 `String` 安全 `?.clone()` lowering

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `UnitStringOperationDescriptor` 与 `ssa::refine` 中 `String` 安全调用/Elvis lowering 时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@d44eb19cd`（`feature/v1-n03-batch8`，接续 SPEC-1191） |
| 提交 | `bed1e50c2` |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md) |

## 范围

1. 在 `crates/lang-frontend/src/type_checking/compilation_unit/bodies/string.rs` 为 `UnitStringOperationDescriptor` 增加 `result_type`、`safe` 字段及 `new_safe` / `is_safe`。
2. 在 `crates/lang-frontend/src/type_checking/compilation_unit/bodies/checker/string.rs` 放行 `String` 与 `String?` 接收者上的 `?.clone()`，结果类型登记为 `String?`。
3. 在 `crates/lang-codegen/src/ssa/refine/subset/scalar_text.rs` 的 `string_operation` 中校验并准入安全 `?.clone()`（支持借用 `String?` 形参、局部、临时值与非空 `String` 接收者）。
4. 在 `crates/lang-codegen/src/ssa/refine/build/scalar_text.rs` 与新拆分的子模块 `safe_clone.rs` 中实现 `clone_safe_string`（保持 `build/scalar_text.rs` 976 行 ≤ 1000），并修正 `clone_borrowed_string` 使用 `receiver_ty` 作为 `ROp::StringClone` 的结果类型（修复非空 `String` 上 `?.clone()` 双重包装引发的 `InvalidModel`）。
5. 在 `crates/lang-codegen/src/ssa/refine/elvis.rs` 的 `owned_call_temporary_join` 中放行安全 `string_operation`（支持 `s?.clone() ?: "none"`）。
6. 在 `crates/lang-cli/tests/native_cli/elvis_value_delivery.rs` 新增 `safe_string_clone_lowers_nullable_and_non_null_receivers`。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口回归 | `cargo test -p lang-cli --test native_cli elvis_value_delivery::` | **7/7 通过**（4.70s），含新增 `safe_string_clone_lowers_nullable_and_non_null_receivers`。 |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（1m 23s）。 |
| 行数检查 | `wc -l`（所有改动 Rust 文件） | `build/scalar_text.rs` 976、`safe_clone.rs` 116、`subset/scalar_text.rs` 980、`elvis.rs` 942、`checker/string.rs` 195、`string.rs` 111、`elvis_value_delivery.rs` 328（全部 ≤ 1000）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

## 后续边界

- 验证过程中确认 `cloneOpt(a) ?: "x"`（Elvis 左侧普通调用传入 `String?` 局部实参）仍受 `owned_call_temporary_join` 的 `scalar_call_arguments` 约束限制，不在本次范围内。

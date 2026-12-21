# SPEC-1146：safe_member 准入并支持可空 Copyable value class 借用形参

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护可空 Copyable 值类形参的 `?.` 安全成员链时 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-1140-1142`，`main@0797d6b84` |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 所属 Phase | 4、5 |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md) |
| 前置 | [SPEC-0931](0931-safe-member.md)、[SPEC-1145](1145-value-construction-expected-nullable.md) |

## 背景与目标

`fun readOpt(o: Outer?): Int? = o?.inner?.v` 等使用可空 Copyable `value class` 借用形参作为 `safe_member` 接收者的写法先前在 `subset/safe_member.rs` 与 `build/safe_member.rs` 中仅允许 `borrowed_nullable_class_inner`（普通 `class`），导致拒绝为 `UnsupportedNode`；同时 SSA 校验器 `verify_non_null_edge` 对 `NullableLoanBranch` 仅接受 `NullableHandle` 与可空 `String`。

## 实现摘要

- `crates/lang-codegen/src/ssa/refine/subset/safe_member.rs`：放行可空 Copyable `value class` 的 `ParameterMode::Borrow` 形参。
- `crates/lang-codegen/src/ssa/refine/build/safe_member.rs`：`named_safe_receiver` 接纳可空 Copyable `value class` 借用形参；在 `RTerm::NullBranch` 前经 `ROp::ReadLoan` 读取值副本，避免放宽 `NullableLoanBranch` 校验器与 LLVM 后端。
- `crates/lang-cli/tests/native_cli/safe_member.rs`：新增 `safe_member_reads_nullable_copyable_value_class_parameter` 双入口原生回归测试。

## 已知边界

- 直接在 Elvis 左侧调用含 `value class` 实参的函数（如 `readOpt(Outer(Inner(1))) ?: -1`）仍属独立缺口（`UnsupportedNode`），本片测试先绑定结果变量再接 Elvis。

## 验证

- `cargo test -p lang-cli --test native_cli safe_member`：28/28 通过（16.73s）。
- `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings`：0 warnings。

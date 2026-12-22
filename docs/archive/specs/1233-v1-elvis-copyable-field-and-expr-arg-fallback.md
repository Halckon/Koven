# SPEC-1233：Copyable Elvis 右侧准入纯字段投影与含算术实参的值类/枚举构造回退

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `copyable_construction_fallback` 对 Elvis 右侧字段投影与纯表达式实参构造的准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@221d33a01`（`feature/v1-n03-batch14`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 根因：`copyable_construction_fallback` 仅放行字面量或名称实参的值类/枚举构造，导致 `x ?: h.v`、`x ?: h.p`、`x ?: h.p.b`（纯 Copyable 字段投影）与 `x ?: Pair(k + 1, k * 2)`（纯标量算术实参构造）报 `UnsupportedNode`。
2. 修复：
   - `crates/lang-codegen/src/ssa/refine/elvis/position.rs`：扩展 `copyable_construction_fallback` 准入接收者为纯 Copyable 读取链的字段投影，并新增 `pure_copyable_read`（递归深度 ≤ 16，允许 `Group`、`Literal`、`Name`、字段投影与纯算术/位运算/一元 `+`/`-`/`!`），用于字段投影接收者与构造实参。`elvis.rs` 保持 1000 行不变。
3. 回归测试（`crates/lang-cli/tests/native_cli/nullable_elvis_extended.rs`）：新增 `copyable_elvis_admits_field_and_expr_arg_construction_fallbacks_on_both_entries`。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli nullable_elvis` | **45/45 通过**（14.66s），含新增 `copyable_elvis_admits_field_and_expr_arg_construction_fallbacks_on_both_entries`。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（24.09s）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

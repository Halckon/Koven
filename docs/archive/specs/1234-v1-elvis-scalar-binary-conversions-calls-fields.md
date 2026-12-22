# SPEC-1234：Copyable 标量二元 Elvis 回退准入受检转换、纯标量调用与字段投影

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `scalar_binary_fallback` 对 Elvis 右侧纯算术复合操作数的准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@221d33a01`（`feature/v1-n03-batch14`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 根因：`scalar_binary_fallback` 仅放行字面量与名称作为二元/一元算术操作数，导致 `x ?: (y.toInt() + 1)`、`x ?: (doubleAdd(k) + 2)`、`x ?: (b.v * 3)` 报 `UnsupportedNode`。
2. 修复：
   - `crates/lang-codegen/src/ssa/refine/elvis/fallback.rs`：扩展 `scalar_binary_fallback` 中的 `operand_ok`，复刻/复用 `copyable_construction_fallback`（纯 Copyable 字段投影）、`checked_scalar_conversion_fallback`（非空受检标量转换）与 `scalar_call_arguments`（无接收者顶层声明的纯标量/零参 `Owned` 调用）。`elvis.rs` 保持 1000 行不变。
3. 回归测试（`crates/lang-cli/tests/native_cli/nullable_elvis_extended.rs`）：新增 `copyable_scalar_binary_elvis_admits_conversions_calls_and_fields_on_both_entries`。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli nullable_elvis` | **46/46 通过**（12.85s），含新增 `copyable_scalar_binary_elvis_admits_conversions_calls_and_fields_on_both_entries`。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（22.88s）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

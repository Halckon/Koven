# SPEC-1240：非标量 Copyable Elvis 右侧准入 `if` 与 `when` 构造回退

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `copyable_value_join` 与 `scalar_binary_fallback` 对非标量 Copyable `if`/`when` 表达式回退的准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@221d33a01`（`feature/v1-n03-batch14`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 根因：`elvis.rs` 中 `scalar_binary_fallback` 被 `scalar` 门禁限制，且 `operand_ok` 的 `Expression::Call` 分支未先放行 `copyable_construction_fallback`，导致 `p ?: if (flag) Pair(1, 2) else Pair(3, 4)` 与 `p ?: when (k) { 0 -> Pair(10, 20); else -> Pair(30, 40) }` 报 `UnsupportedNode`。
2. 修复：
   - `crates/lang-codegen/src/ssa/refine/elvis.rs`：移除 `scalar_binary_fallback` 调用前的 `scalar &&` 门禁（净增 0 行，保持 1000 行）。
   - `crates/lang-codegen/src/ssa/refine/elvis/fallback.rs`：新增 `is_scalar_ty` 守卫，仅对一元/二元算术及非构造调用保留标量限制；`Expression::If`（含 `else`）与 `Expression::When` 对任意 `Copyable` 载荷开放，且分支内 `Expression::Call` 优先检查 `copyable_construction_fallback`。
3. 回归测试（`crates/lang-cli/tests/native_cli/nullable_elvis_extended.rs`）：新增 `copyable_non_scalar_elvis_admits_if_and_when_fallbacks_on_both_entries`。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli nullable_elvis` | **52/52 通过**（18.88s），含新增 `copyable_non_scalar_elvis_admits_if_and_when_fallbacks_on_both_entries`。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（25.27s）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

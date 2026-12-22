# SPEC-1221：`IntRange` 与 `LongRange` 的 `<T : Equatable>` 与直接 `==` / `!=` 降级

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `ValueEquality::nominal` 与整数区间等值比较降级时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@18935c3de`（`feature/v1-n04-batch10`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [L1](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 在 `crates/lang-codegen/src/ssa/refine/value_equality.rs` 的 `ValueEquality::nominal` 中放行 `BuiltinType::IntRange | BuiltinType::LongRange`，复用既有 `ValueEquality::Range` 与 `ROp::IntegerRangeEqual`。
2. 在 `crates/lang-cli/tests/native_cli/equality_capability.rs` 新增 `equatable_integer_range_equality_and_generic_bound_work`，经 `super::assert_both_native_entries` 覆盖闭区间、半开区间（`1..3 == 1..<4`）、不等区间及空区间（`3..1 == 5..2`、`3L..1L == 5L..2L`）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli equality_capability::` | **5/5 通过**（3.86s），含新增 `equatable_integer_range_equality_and_generic_bound_work`。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（32.23s）；改动文件 `value_equality.rs` 226 行、`equality_capability.rs` 135 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

# SPEC-1263：String `when` 局部 `val` 候选准入

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 String `when` 分支局部绑定候选借用与清理时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-batch17@1bb0f78df` |
| 代码提交 | `f9b8bee35` |
| 所属 Phase | 2、3、4 |
| 路线图 | [N02](../../roadmap/by-stage.md) |
| 规范 | [Guide 06](../../guide/06-blocks-control-flow.md) |

## 范围

1. 在 `crates/lang-frontend/src/ownership_checking/compilation_unit/dataflow/drop_planner/string_when.rs` 的 `string_when_candidates` 中放宽 `Expression::Name`：除既有 `ValueParameter`（`OwnershipBindingKind::Shared`）外，准入非 `const` 的局部 `SymbolKind::Variable` `String` 绑定（`!self.checker.bindings.contains_key(&symbol)` 且 `non_null_use` 为 `None`），归类为 `StringWhenCandidate::Borrowed`。
2. 在 `crates/lang-codegen/src/ssa/refine/subset/named_route/when.rs` 的 `string_when_candidate` 中同步放宽 `Expression::Name`，准入本单元 `formed_owned_locals()` 中的 `SymbolKind::Variable` `String` 绑定（`non_null_use` 为 `None`）。
3. 在 `crates/lang-codegen/src/ssa/refine/build/when/string.rs` 新增 `string_when_name_candidate`：参数直接观察既有 loan，局部 owned `String` 通过 `owner_loan(..., LoanKind::Shared, ...)` 创建短借用；在 `build/when.rs` 发出 `ROp::StringEqual` 后立即 `ROp::BorrowEnd`，并在 `WhenComparisonCompleted` 后消费 `UnitDropPoint::AfterExpression(self.unit(condition))`（修复末次使用候选时的 `drop_check` `MissingFact`）。
4. 为保持 `build/when.rs` ≤ 1000 行，将 `intersect_temporaries` 迁入 `crates/lang-codegen/src/ssa/refine/build/when/joins.rs` 并更新 `build/when/boolean.rs` 调用点。
5. 在 `crates/lang-cli/tests/native_cli/nullable_when_copyable.rs` 新增 `string_when_supports_local_val_candidates_on_both_entries`，覆盖非空 `String` 主语下 `when` 后继续使用 `first` 与可空 `String?` 主语下 `target` 末次使用（单文件与项目双入口）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `cargo test -p lang-cli --test native_cli nullable_when_copyable` | **9/9 通过**（4.15s，含新增 `string_when_supports_local_val_candidates_on_both_entries`）。 |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（1m 01s）；`string_when.rs` 449 行、`subset/named_route/when.rs` 699 行、`build/when.rs` 994 行、`build/when/string.rs` 19 行、`build/when/joins.rs` 62 行、`nullable_when_copyable.rs` 450 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

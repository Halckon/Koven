# SPEC-1299：可变字段接收者的容器元素赋值与复合赋值支持

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `h.xs[i] = v` / `this.xs[i] = v` / `outer.inner.xs[i] = v` 与 `+=` 时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-batch19@c1b8c31e1` |
| 所属 Phase | 2、3、4 |
| 路线图 | [L20](../../roadmap/by-stage.md) |
| 规范 | [Guide 12](../../guide/12-collections-destructuring.md) |

## 范围

1. 新增 `crates/lang-codegen/src/ssa/refine/subset/container/element_assign.rs`，从 `subset/container.rs` 抽离 `is_element_target`、`element_assignment` 与 `element_compound_assignment`（使 `subset/container.rs` 降至 853 行），并在 `element_assignment`（`Copyable` 元素）与 `element_compound_assignment`（数值元素）中准入 `mutable_field_projection`。
2. 在 `crates/lang-codegen/src/ssa/refine/build/element_swap.rs` 与 `crates/lang-codegen/src/ssa/refine/build/value/compound.rs` 中，为 `is_field_projection(receiver_expr)` 分支通过 `nested_owner_loans` + `borrow_exclusive_element` 发出 `ReadLoan`/`LoanMutate`、`BorrowEnd`、逆序 `end_owner_loan` 以及 `UnitDropPoint::AfterExpression(receiver)`。
3. 在 `crates/lang-codegen/src/ssa/verify_ownership/element_swap.rs` 中：
   - `check_provider` 除 `inout::is_parameter_loan` 外，同时接受 `receiver_field_exchange::is_current_receiver_field_loan` 与 `is_exclusive_field_loan`；
   - `borrow_conflicts` 对 `provider` 的 `reborrows.has_exact_ancestor(provider, *loan)` 豁免冲突，使派生自 `ExclusiveHeapFieldLoan` 链的元素独占借用不会与自身祖先独占借用冲突。
4. 在 `crates/lang-cli/tests/native_cli/collection_swap.rs` 新增 `container_field_index_and_compound_assignment_work_on_both_entries`，覆盖单文件与项目双入口的 `h.xs[i] = v`、`h.xs[i] += d`、`this.xs[i] = v`（`inout fun`）与嵌套 `outer.inner.xs[i]`（`Array<Int>` 与 `MutableList<Int>`）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `cargo test -p lang-cli --test native_cli collection_swap` | **10/10 通过**（7.89s，含新增 `container_field_index_and_compound_assignment_work_on_both_entries`）。 |
| 文件行数门禁 | `wc -l`（改动 `.rs` 文件） | 全部 ≤ 1000 行（`subset/container.rs` 853 行、`element_swap.rs` 638 行、`collection_swap.rs` 533 行、`build/element_swap.rs` 469 行、`build/value/compound.rs` 300 行、`element_assign.rs` 163 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

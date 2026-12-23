# SPEC-1282：可变字段接收者的 `MutableList<T>` 变更方法支持

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `h.xs.*` / `this.xs.*` / `outer.inner.xs.*` 的 `MutableList<T>` 变更方法时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-batch19@61153e5fe` |
| 所属 Phase | 2、3、4 |
| 路线图 | [L20](../../roadmap/by-stage.md) |
| 规范 | [Guide 12](../../guide/12-collections-destructuring.md) |

## 范围

1. 在 `crates/lang-codegen/src/ssa/refine/subset/container.rs` 的 `mutable_list_owner` 中增加 `|| self.mutable_field_projection(receiver.expression(), container_ty)`，与 `swap.rs` 对齐。
2. 在 `crates/lang-codegen/src/ssa/refine/build/container/mutate.rs` 抽取 `mutate_target` 与 `finish_mutate_field_loans`，对字段投影接收者复用 `nested_owner_loans` / `end_owner_loan` 并发射 `ROp::ContainerMutateInout`，覆盖 `clear`、`removeAt`、`removeFirst`、`removeLast`、`insertAt` 五种操作（含 `inout` 方法 `this.xs.*`、普通函数 `h.xs.*` 及多层嵌套 `outer.inner.xs.*`）。
3. 在 `crates/lang-codegen/src/ssa/verify_ownership/element_swap.rs` 的 `verify_container_mutate_inout` 中放行全部来源均为 `exclusive_field_base` 的独占堆字段借用。
4. 在 `crates/lang-cli/tests/native_cli/collection_swap.rs` 新增 `mutable_list_field_mutating_ops_work_on_both_entries`，覆盖单文件与项目双入口的 Copyable（`Int`）、`inout fun reset()`、嵌套字段与 MoveOnly（带 `deinit` 的 `Token`）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `cargo test -p lang-cli --test native_cli collection_swap` | **7/7 通过**（6.01s，含新增 `mutable_list_field_mutating_ops_work_on_both_entries`）。 |
| 文件行数门禁 | `wc -l`（改动 `.rs` 文件） | 全部 ≤ 1000 行（`subset/container.rs` 997 行、`element_swap.rs` 626 行、`mutate.rs` 290 行、`collection_swap.rs` 418 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

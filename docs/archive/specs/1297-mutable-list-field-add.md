# SPEC-1297：可变字段接收者的 `MutableList<T>.add` 支持

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `h.xs.add(v)` / `outer.inner.xs.add(v)` 的 `MutableList<T>.add` 时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-batch19@cf5b5732e` |
| 所属 Phase | 2、3、4 |
| 路线图 | [L20](../../roadmap/by-stage.md) |
| 规范 | [Guide 12](../../guide/12-collections-destructuring.md) |

## 范围

1. 在 `crates/lang-codegen/src/ssa/refine/subset/container.rs` 的 `container_append` 中增加 `&& !self.mutable_field_projection(receiver, container_ty)` 准入分支。
2. 在 `crates/lang-codegen/src/ssa/refine/build/container.rs` 的 `container_append` 中，对 `self.inputs.is_field_projection(receiver)` 路径复用 `nested_owner_loans` / `end_owner_loan` 并发射 `ROp::ContainerAppendInout`。
3. 在 `crates/lang-codegen/src/ssa/verify_ownership/element_swap.rs` 抽取 `is_exclusive_field_loan` 并在 `loan_parameter_requirement` 与 `verify_container_mutate_inout` 中共同复用，放行全部来源均为 `exclusive_field_base` 的独占堆字段借用。
4. 在 `crates/lang-cli/tests/native_cli/collection_swap.rs` 新增 `mutable_list_field_add_works_on_both_entries`，覆盖单文件与项目双入口的 `h.xs.add(v)`、多层嵌套 `o.inner.xs.add(20)` 与 MoveOnly（带 `deinit` 的 `Token`）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `cargo test -p lang-cli --test native_cli collection_swap` | **8/8 通过**（6.17s，含新增 `mutable_list_field_add_works_on_both_entries`）。 |
| 文件行数门禁 | `wc -l`（改动 `.rs` 文件） | 全部 ≤ 1000 行（`subset/container.rs` 1000 行、`build/container.rs` 866 行、`element_swap.rs` 633 行、`collection_swap.rs` 458 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

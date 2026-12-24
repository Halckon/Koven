# SPEC-1295：`inout MutableList<T>` 变更方法支持（`clear`/`removeAt`/`removeFirst`/`removeLast`/`insertAt`）

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `inout MutableList<T>` 变更方法 SSA/LLVM lowering 时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@a958b736b` |
| 所属 Phase | 2、3、4 |
| 路线图 | [L20](../../roadmap/by-stage.md) |
| 规范 | [Guide 12](../../guide/12-collections-destructuring.md) |

## 范围

1. 在 `crates/lang-codegen/src/ssa/model/operation.rs`（并在 `ssa/model.rs` 重导出）新增 `MutableListMutationKind` 与单一紧凑 SSA 指令 `Operation::ContainerMutateInout { loan, kind, index, element }`，覆盖 `clear`、`removeAt`、`removeFirst`、`removeLast`、`insertAt` 五种 `inout MutableList<T>` 变更操作。
2. 补齐 `refine/body.rs`、`refine/body/operands.rs`、`refine/emit.rs`、`render.rs`、`verify_operation/container.rs`、`verify_operation.rs`、`verify_ownership/element_swap.rs`（含允许 `inout` 参数借用）、`verify_ownership/operation.rs`、`verify_ownership/aliases/provider_lifetime.rs`、`verify_ownership/field_exchange/closure_escape.rs`、`llvm/runtime/requirements.rs`、`llvm/adapter/instruction.rs`、`llvm/adapter/instruction/container.rs` 全链路支持。
3. 在 `crates/lang-codegen/src/ssa/refine/subset/container.rs` 放开 `mutable_list_owner` 以接受非 `Borrow` 参数绑定；将五种变更方法的构建逻辑抽离至新建的 `crates/lang-codegen/src/ssa/refine/build/container/mutate.rs`，在 `self.inout_loan(symbol)` 命中时发射 `ROp::ContainerMutateInout`。
4. 在 `crates/lang-cli/tests/native_cli/collection_swap.rs` 新增 `inout_mutable_list_mutating_ops_work_on_both_entries`，覆盖 Copyable（`Int`）与 MoveOnly（带 `deinit` 的 `Token`）在单文件与项目双入口的执行与析构顺序。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `cargo test -p lang-cli --test native_cli collection_swap` | **6/6 通过**（5.88s，含新增 `inout_mutable_list_mutating_ops_work_on_both_entries`）。 |
| 文件行数门禁 | `wc -l`（所有改动 `.rs` 文件） | 全部 ≤ 1000 行（最大：`subset/container.rs` 996 行、`verify_ownership/operation.rs` 995 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

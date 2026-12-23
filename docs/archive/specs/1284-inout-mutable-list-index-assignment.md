# SPEC-1284：`inout MutableList<T>` 元素赋值与复合赋值支持

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `inout MutableList<T>` 的 `xs[i] = v` / `xs[i] += d` 时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-batch19@0ac88adea` |
| 所属 Phase | 2、3、4 |
| 路线图 | [L20](../../roadmap/by-stage.md) |
| 规范 | [Guide 12](../../guide/12-collections-destructuring.md) |

## 范围

1. 在 `crates/lang-codegen/src/ssa/refine/element_swap.rs` 保留 `inout_array_element_formal` 供原有 `Array<T>` 借用实参/替换契约使用，抽取 `inout_element_formal(target, allow_mutable_list)` 并新增 `inout_mutable_element_formal`（同时支持 `Array<T>` 与 `MutableList<T>` 的整数/浮点内建元素）。
2. 在 `crates/lang-codegen/src/ssa/refine/subset/container.rs`、`crates/lang-codegen/src/ssa/refine/build/element_swap.rs` 与 `crates/lang-codegen/src/ssa/refine/build/value/compound.rs` 中，将 `element_assignment` 与 `element_compound_assignment` 切换为调用 `inout_mutable_element_formal`。
3. 在 `crates/lang-cli/tests/native_cli/collection_swap.rs` 新增 `inout_mutable_list_index_and_compound_assignment_work_on_both_entries`，覆盖单文件与项目双入口的 `inout MutableList<Int>` 与 `inout MutableList<Double>` 元素赋值和复合赋值（`=`、`+=`、`*=`）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `cargo test -p lang-cli --test native_cli collection_swap` | **9/9 通过**（6.31s，含新增 `inout_mutable_list_index_and_compound_assignment_work_on_both_entries`）。 |
| 文件行数门禁 | `wc -l`（改动 `.rs` 文件） | 全部 ≤ 1000 行（`subset/container.rs` 1000 行、`collection_swap.rs` 491 行、`element_swap.rs` 451 行、`build/element_swap.rs` 439 行、`build/value/compound.rs` 253 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

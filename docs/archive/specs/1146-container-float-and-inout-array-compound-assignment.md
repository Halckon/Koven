# SPEC-1146：顺序容器浮点元素与 `inout Array<T>` 复合赋值

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核查顺序容器元素的浮点复合赋值与 `inout Array<T>` 形参下标复合赋值 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-1126-1128`，接续 SPEC-1145，提交 `bb0912d36` |
| 所属 Phase | 4，原生验证覆盖 5 |
| 路线图 | [N01](../../roadmap/by-stage.md) |
| 规范 | [Guide 04](../../guide/04-expressions-operators.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md)、[Guide 12](../../guide/12-collections-destructuring.md) |

## 范围

将顺序容器元素复合赋值（`xs[i] += v` 等）从局部整数容器扩展到：
1. `Array<Float>`、`Array<Double>`、`MutableList<Float>`、`MutableList<Double>` 的浮点元素复合赋值；
2. `inout xs: Array<T>` 形参上的整数与浮点元素复合赋值。

保持“索引求值并快照 → 元素定位与边界检查并读取旧值 → RHS 求值 → 算术 → 写回”顺序，确保越界 abort 发生在 RHS 副作用之前，且 RHS 修改索引变量不影响写回位置。

## 路径与约束

- [`element_swap.rs`](../../../crates/lang-codegen/src/ssa/refine/element_swap.rs) 将 `RefineInputs::inout_array_element_formal` 允许的元素类型从 `Int | UByte` 扩展到全部数值内建类型（`is_integer_builtin || is_float_builtin`）。
- [`subset/container.rs`](../../../crates/lang-codegen/src/ssa/refine/subset/container.rs) 在 `element_compound_assignment` 中改用 `numeric_type(element_ty)` 并放行 `inout_array_element_formal` 命中的 `inout Array<T>` 形参。
- [`build/value/compound.rs`](../../../crates/lang-codegen/src/ssa/refine/build/value/compound.rs) 在 `element_compound_assignment` 中对 `inout Array<T>` 通过 `borrow_exclusive_element` + `ReadLoan` + `BorrowEnd` 先读旧值、RHS 后再 `borrow_exclusive_element` + `LoanMutate` + `BorrowEnd` 写回，并复用 `scalar_compound_arithmetic` 支持整数与浮点运算。

## 验收

| 验收项 | 命令或过滤器 | 结果 |
|---|---|---|
| [Refine 路由与验证](../../../crates/lang-codegen/src/ssa/refine_subset_tests/scalar/local_compound.rs) | `cargo test -p lang-codegen --lib local_compound` | 通过（`inout Array<Int>`、`inout Array<Double>` 与 `MutableList<Float>` 均路由 Refine） |
| [原生双入口](../../../crates/lang-cli/tests/project_cli/compound_assignment.rs) | `cargo test -p lang-cli --test project_cli compound_assignment` | 通过（单文件与 `--project` 双入口：`inout Array<Int/Double>`、索引预快照、`MutableList<Float>`、`Array<Double>` 取余，以及越界 abort 先于 RHS 副作用校验） |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | 0 警告通过 |

本片仅执行 macOS arm64 定向验收，未运行全仓测试或双宿主远端 CI。

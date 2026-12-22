# SPEC-1192：Copyable 可空形参 Elvis 支持通用表达式位置

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 Copyable 可空形参 Elvis 准入位置时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@e136763fd`（`feature/v1-1175-batch`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 放宽 `copyable_value_join`（`crates/lang-codegen/src/ssa/refine/elvis.rs`）：移除 Copyable 可空 `Value`/`Borrow` 形参仅限 `direct_return_value` 与 `inputs.return_type == payload` 的限制，允许在局部绑定初始化、函数实参、算术操作数等通用表达式位置使用；`build/expression/elvis.rs` 中的 `copyable_elvis_join` 无需改动。
2. 移除因此成为死代码的 `direct_return_value`（`crates/lang-codegen/src/ssa/refine/elvis/position.rs`）及未使用的 `RefineBody` 导入。
3. 在 `crates/lang-cli/tests/native_cli/nullable_elvis.rs` 中：
   - 新增 `nullable_copyable_parameter_elvis_works_in_general_expression_positions`（覆盖 `val` 初始化、实参、算术、`toLong()` 与嵌套，单文件与项目双入口）。
   - 将 `nested_scalar_elvis_preserves_parameter_positions_and_rejects_unproven_effects` 中原有的 4 条参数位置用例转为双入口正例断言；保留 4 条未证实副作用（`inout`、移动 `String`、传入 `Boxed`、右侧 `return`）的 `UnsupportedNode` 拒绝断言。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `nullable_elvis::nullable_copyable_parameter_elvis_works_in_general_expression_positions` | **1/1 通过**（3.12s，单文件与项目双入口）。 |
| 旧位置限制更新 | `nullable_elvis::nested_scalar_elvis_preserves_parameter_positions_and_rejects_unproven_effects` | **1/1 通过**（6.74s）；其余 37 项 `nullable_elvis::` 测试均已通过（全套 38/38）。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（35.33s）；`elvis.rs` 975 行、`elvis/position.rs` 532 行、`nullable_elvis.rs` 988 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

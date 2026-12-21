# SPEC-1145：`inout` 标量形参的整数与浮点复合赋值

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核查 `inout` 标量形参的复合赋值（`+=`, `-=`, `*=`, `/=`, `%=`） · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-1126-1128`，基于 `origin/main@78c5a6232`，提交 `5bad19aca` |
| 所属 Phase | 2、4，原生验证覆盖 5 |
| 路线图 | [N01](../../roadmap/by-stage.md) |
| 规范 | [Guide 04](../../guide/04-expressions-operators.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md) |

## 范围

将语句位置的标量复合赋值（`+=`, `-=`, `*=`, `/=`, `%=`）从局部变量扩展到 `inout` 标量形参，覆盖所有内建整数类型以及 `Float` / `Double`。RHS 求值前通过 `ReadLoan` 读取旧值快照，算术完成后通过 `LoanMutate` 写回独占借用槽；整数保持 `CheckedArithmetic` 溢出/除零检查，浮点使用 `FloatArithmetic`。

## 路径与约束

- 前端 [`assignment.rs`](../../../crates/lang-frontend/src/type_checking/compilation_unit/bodies/checker/assignment.rs) 在 callable-local 浮点复合赋值语句检查中放开 `SymbolKind::ValueParameter`，并沿用既有 `inout` 所有权与借用冲突检查。
- 细化层准入拆出 [`subset/compound.rs`](../../../crates/lang-codegen/src/ssa/refine/subset/compound.rs)，统一 `numeric_type` 判定并在 `compound_assignment` 中接纳 `None | Some(ParameterMode::Inout)`；同时收敛 [`subset/expression.rs`](../../../crates/lang-codegen/src/ssa/refine/subset/expression.rs) 尺寸。
- 细化层构建拆出 [`build/value/compound.rs`](../../../crates/lang-codegen/src/ssa/refine/build/value/compound.rs)，提取共享 `scalar_compound_arithmetic` 辅助，并在 `inout_loan` 路径按“先 `ReadLoan` 快照旧值 → 求值 RHS → 算术 → `LoanMutate` 写回”下沉。

## 验收

| 验收项 | 命令或过滤器 | 结果 |
|---|---|---|
| [Refine 路由与验证](../../../crates/lang-codegen/src/ssa/refine_subset_tests/scalar/local_compound.rs) | `cargo test -p lang-codegen --lib local_compound` | 通过（含 `inout Int` 5 运算与 `inout Double` 4 运算，SSA verifier + LLVM IR 渲染） |
| [原生双入口](../../../crates/lang-cli/tests/project_cli/compound_assignment.rs) | `cargo test -p lang-cli --test project_cli compound_assignment` | 通过（单文件与 `--project` 双入口：`Int`/`Long`/`Float`/`Double`、自引用 `x += x + 1` 与 RHS 修改 `x` 的预快照验证） |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings` | 0 警告通过 |

本片仅执行 macOS arm64 定向验收，未运行全仓测试或双宿主远端 CI。

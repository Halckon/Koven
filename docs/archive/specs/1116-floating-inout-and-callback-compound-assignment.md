# SPEC-1116：inout 浮点与同步回调独占捕获的复合赋值

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护前端数值复合赋值准入及 refine 浮点 `inout`/回调独占捕获复合赋值时 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-1112-1113`，`main@aaefbdff1` |
| 路线图 | [N04、S3](../../roadmap/by-stage.md) |
| 所属 Phase | 4、5 |
| 规范 | [Guide 04](../../guide/04-expressions-operators.md)、[Guide 07](../../guide/07-calls-lambdas-closures.md#mutating-closure)、[Guide 12](../../guide/12-collections-destructuring.md#回调合同) |
| 前置 | [SPEC-1135](../../archive/specs/1135-inout-and-callback-compound-assignment.md)、[SPEC-1136](../../archive/specs/1136-scalar-synchronous-map-captures.md) |

## 目标与边界

将 `Float` 与 `Double` 的语句位置复合赋值（`+=`、`-=`, `*=`、`/=`、`%=`）从仅限当前可调用体局部变量扩展到 `inout` 浮点形参以及同步映射回调内独占捕获的局部浮点累加器，与整数复合赋值保持一致。
不改变非数值类型、容器元素复合赋值或 ABI。

[前端赋值类型检查](../../../crates/lang-frontend/src/type_checking/compilation_unit/bodies/checker/assignment.rs)将数值根绑定的语句复合赋值统一按 `is_numeric` 准入并移除仅用于拦截捕获/形参浮点复合赋值的局部归属检查；[细化子集表达式准入](../../../crates/lang-codegen/src/ssa/refine/subset/expression.rs)放开浮点 `ParameterMode::Inout` 复合赋值，复用既有 `ReadLoan` + `FloatArithmetic` + `LoanMutate` 构建路径。

## 验收

本机 macOS arm64 使用 Cargo `--offline --locked`。

| 验收项 | 命令或过滤器 | 实际结果 |
|---|---|---|
| `inout` 浮点复合赋值 | `cargo test --locked --offline -p lang-codegen --lib -- local_compound` | 3 项通过，验证 `Double` 五种复合赋值发出 5 次 `LoanMutate` 及 `Float` `inout` 原生运行正确 |
| 同步映射浮点累加器 | `cargo test --locked --offline -p lang-cli --test native_cli -- mutating_sequence_map_supports_floating_compound_assignment_accumulators mutating_sequence_map_supports_compound_assignment_counters` | 2 项通过，覆盖 `List<Double>`、`View<Double>`、`Array<Float>` 与 `MutableList<Double>` 在双入口的浮点 `+=` 写回及 `inout Double` 复合赋值 |
| 前端赋值回归 | `cargo test --locked --offline -p lang-frontend --lib -- compound assignment` | 16 项通过 |
| 格式、Clippy 与尺寸 | `cargo fmt --check`、`cargo clippy --locked --offline -p lang-frontend -p lang-codegen -p lang-cli --lib --tests -- -D warnings` | 全部通过，修改文件均不超过 1000 行 |

本片未运行全量测试、双宿主 CI 或发布门禁。

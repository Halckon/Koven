# SPEC-1135：inout 整数与同步回调独占捕获的复合赋值

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 refine 复合赋值与同步回调独占捕获时 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-1112-1113`，`main@aaefbdff1` |
| 路线图 | [N04、S3](../../roadmap/by-stage.md) |
| 所属 Phase | 4、5 |
| 规范 | [Guide 04](../../guide/04-expressions-operators.md)、[Guide 07](../../guide/07-calls-lambdas-closures.md#mutating-closure)、[Guide 12](../../guide/12-collections-destructuring.md#回调合同) |
| 前置 | [SPEC-1109](../../archive/specs/1109-synchronous-list-callback-captures.md)、[SPEC-1113](../../archive/specs/1113-array-mutable-list-map-captures.md) |

## 目标与边界

让所有权细化层的整数复合赋值（`+=`、`-=`, `*=`、`/=`、`%=`）支持 `inout` 整数形参以及同步映射回调内独占捕获的局部 `Int` 计数器。
与前端现有准入保持一致，仅开放整数类型；浮点复合赋值仍限于局部变量，不改变前端语义、ABI 或运行时。

[表达式准入](../../../crates/lang-codegen/src/ssa/refine/subset/expression.rs)放开 `ParameterMode::Inout` 的整数复合赋值并核对前端赋值描述符。
[值构建](../../../crates/lang-codegen/src/ssa/refine/build/value.rs)在求值右操作数前通过 `ReadLoan` 读取独占借用原值，复用受检整数运算与溢出中止分支，最后通过 `LoanMutate` 写回。

## 验收

本机 macOS arm64 使用 Cargo `--offline --locked`。

| 验收项 | 命令或过滤器 | 实际结果 |
|---|---|---|
| `inout` 整数复合赋值 | `cargo test --locked --offline -p lang-codegen --lib -- local_compound` | 2 项通过，验证 `Int` 五种复合赋值发出 5 次 `LoanMutate` 及 `Long` `inout` 原生运行正确 |
| 同步映射回调复合赋值 | `cargo test --locked --offline -p lang-cli --test native_cli -- mutating_sequence_map mutating_list_callback` | 12 项通过，覆盖 `List<Int>`、`View<Int>`、`Array<Int>` 与 `MutableList<Int>` 在单文件与项目两入口的 `+=`、`*=`、`-=` 计数器更新 |
| 格式、Clippy 与尺寸 | `cargo fmt --check`、`cargo clippy --locked --offline -p lang-codegen -p lang-cli --lib --tests -- -D warnings` | 全部通过，修改文件均不超过 1000 行 |

本片未运行全量测试、双宿主 CI 或发布门禁。

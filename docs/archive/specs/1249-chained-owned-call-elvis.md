# SPEC-1249：链式 owned 可空调用临时值 Elvis 汇合

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 owned 调用临时值 Elvis 右侧链准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-n03-batch13@c0df38bd4` |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 在 `crates/lang-codegen/src/ssa/refine/elvis/position.rs` 新增 `value_or_elvis_chain`：允许沿外层 Elvis 右侧链（及括号分组）递归定位内层 Elvis 表达式（如 `f(a) ?: g(b) ?: "c"` 中的 `g(b) ?: "c"`），同时保持 `call_argument` 检查不变；在 `statement_value` 中用于 `val` 初始化器与 `return` 值。
2. 在 `crates/lang-codegen/src/ssa/refine/elvis.rs` 的 `owned_call_temporary_join` 中，`RefineBody::Expression(body)` 分支复用 `position::value_or_elvis_chain`。`refine/build/expression/elvis.rs` 的 `owned_call_temporary_elvis_join` 已有清晰的 `temporaries` 清理与 `JoinViews` 平衡校验，无需改动。
3. 在 `crates/lang-cli/tests/native_cli/nullable_elvis_extended.rs` 新增 `chained_owned_call_elvis_short_circuits_and_drops_once`（覆盖表达式体 `exprChain`、块返回 `blockChain`、局部 `val` 初始化非资源 `class Tag` 的 `localTagChain`，单文件与项目双入口）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `cargo test -p lang-cli --test native_cli nullable_elvis` | **42/42 通过**（27.76s，含新增 `chained_owned_call_elvis_short_circuits_and_drops_once`）。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（36.58s）；`elvis.rs` 988 行、`elvis/position.rs` 707 行、`nullable_elvis_extended.rs` 239 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

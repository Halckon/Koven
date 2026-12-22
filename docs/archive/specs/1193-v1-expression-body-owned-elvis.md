# SPEC-1193：表达式体 `own` 可空形参 Elvis 支持直接返回汇合

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `own String?` / `own Box?` 具名形参 Elvis 表达式体准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@e136763fd`（`feature/v1-1175-batch`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 放宽 `named_owned_parameter_join`（`crates/lang-codegen/src/ssa/refine/elvis.rs`）：除块体 `top_level_value` 外，允许表达式体 `RefineBody::Expression(body)` 直接作为 `own String?` / `own` 普通类可空形参的 Elvis 汇合结果（与 `owned_call_temporary_join` 对齐）。
2. 在 `crates/lang-cli/tests/native_cli/elvis_value_delivery.rs` 新增 `expression_body_owned_parameter_elvis_joins_string_and_class_fallbacks`（覆盖 `own String?` 字面量、插值与 `own Box?` 构造回退，单文件与项目双入口）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `elvis_value_delivery::` | **5/5 通过**（8.30s，含新增 `expression_body_owned_parameter_elvis_joins_string_and_class_fallbacks`）。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（26.27s）；`elvis.rs` 980 行、`elvis_value_delivery.rs` 269 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

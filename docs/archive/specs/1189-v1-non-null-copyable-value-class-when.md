# SPEC-1189：非空 Copyable `value class` 主体 `when` 结构等值匹配

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `when` 对非空 Copyable `value class` 主体的准入与结构相等分支降级时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@d44eb19cd`（`feature/v1-n03-batch8`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [N02](../../roadmap/by-stage.md) |
| 规范 | [Guide 06](../../guide/06-blocks-control-flow.md) |

## 范围

1. 在 `crates/lang-codegen/src/ssa/refine/subset/named_route/when.rs` 中，为满足 `Copyability::Copyable`、`NominalKind::ValueClass` 且存在 `ValueEquality::nominal` 计划的非空 `value class` 主体放通 `subject_ok`。
2. 在 `crates/lang-codegen/src/ssa/refine/build/when.rs` 的等值条件分支中，复用 `SPEC-1176` 已公开的 `branch_value_equality` 执行结构相等比较（单字段与多字段），保持 `build/when.rs` 在 958 行（≤ 1000 行）。
3. 在 `crates/lang-cli/tests/native_cli/nullable_when_copyable.rs` 新增 `non_null_copyable_value_class_when_supports_structural_equality`。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口回归 | `cargo test -p lang-cli --test native_cli nullable_when_copyable::` | **5/5 通过**（3.67s），含新增 `non_null_copyable_value_class_when_supports_structural_equality`。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（1m 39s）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

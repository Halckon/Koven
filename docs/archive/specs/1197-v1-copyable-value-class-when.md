# SPEC-1197：非空与可空 Copyable `value class` 主体 `when` 结构等值匹配

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `when` 对 Copyable `value class` / `value class?` 主体的准入与结构相等分支降级时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@e136763fd`（`feature/v1-1175-batch`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [N02](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 在 `crates/lang-codegen/src/ssa/refine/nullable_when.rs` 新增 `copyable_value_class_type` 与 `nullable_copyable_value_class_inner`（校验 `NominalKind::ValueClass`、`Copyability::Copyable` 及 `ValueEquality::nominal` 可规划）。
2. 在 `crates/lang-codegen/src/ssa/refine/subset/named_route/when.rs` 将 Copyable `value class` 纳入 `subject_ok`，将 `nullable_copy_vc_inner` 纳入 `nullable_inner`。
3. 公开 `build/value.rs` 的 `branch_value_equality` 为 `pub(super)`，并在 `build/when/nullable.rs` 的 `branch_payload_equality` 与 `build/when.rs` 的等值条件分支中复用结构相等计划（覆盖单字段、多字段、`null` 前后序及 `else` 窄化字段读取）。
4. 在 `crates/lang-cli/tests/native_cli/nullable_when_copyable.rs` 新增 `copyable_value_class_when_supports_structural_equality_and_null_branches`。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli nullable_when_copyable::` | **5/5 通过**（5.80s），含新增 `copyable_value_class_when_supports_structural_equality_and_null_branches`。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（39.39s）；改动文件最大 `build/when.rs` 978 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

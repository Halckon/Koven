# SPEC-1224：将 `IntRange?` 与 `LongRange?` 纳入内联可空类型布局

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `is_inline_nullable_inner` 对整数区间可空局部槽位与判空布局的准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@18935c3de`（`feature/v1-l1-batch11`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md)、[L1](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md)、[Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 在 `crates/lang-codegen/src/ssa/unit_lower/type_lower.rs` 的 `is_inline_nullable_inner` 中放行 `BuiltinType::IntRange | BuiltinType::LongRange`，复用既有 `Module::add_inline_nullable_type`（此前仅 `intern_range_get_or_null_result` 路径使用该布局，局部变量初始化如 `val r1: IntRange? = 1..3` 会在 `intern_inner` 报错 `UnsupportedNode`）。
2. 在 `crates/lang-cli/tests/native_cli/equality_capability.rs` 新增 `nullable_integer_range_local_and_null_check_work`，经 `super::assert_both_native_entries` 覆盖 `IntRange?` 与 `LongRange?` 的 `null`/非空初始化、`== null`/`!= null`、`null ==`/`null !=` 以及判空 smart-cast 后的 `in` 成员测试。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli equality_capability::` | **6/6 通过**（4.18s），含新增 `nullable_integer_range_local_and_null_check_work`。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（38.73s）；改动文件 `type_lower.rs` 935 行、`equality_capability.rs` 167 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

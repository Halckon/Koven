# SPEC-1194：可空 Copyable `enum class` `when` 支持 case 等值与 `is` / `!is`

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `Color?` / `Opt?` 等可空 Copyable `enum class` 主体 `when` 准入与 lowering 时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@e136763fd`（`feature/v1-1175-batch`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [N02](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 在 `crates/lang-codegen/src/ssa/refine/nullable_when.rs` 新增 `RefineInputs::nullable_copyable_enum_inner`，识别可空 Copyable `NominalKind::EnumClass` 主体（如 `Color?`、`Opt?`）。
2. 在 `crates/lang-codegen/src/ssa/refine/subset/named_route/when.rs` 放行 `nullable_copyable_enum_inner` 主体、`null` / `case_value_condition` / `type_test_target` selector 及前端已证完备（`closed_after.is_some()`）的无 `else` 分支。
3. 在 `crates/lang-codegen/src/ssa/refine/build/when/nullable.rs` 抽出 `unwrap_copyable_nullable` 并新增 `copyable_nullable_enum_branch`，复用 `case_value_test` / `type_test` 与载荷收窄。
4. 在 `crates/lang-codegen/src/ssa/refine/build/when.rs` 接入 `nullable_enum_root` 与 `TypeTest` 分发，删除多余的不可达通配分支。
5. 在 `crates/lang-cli/tests/native_cli/nullable_when_copyable.rs` 新增 `nullable_copyable_enum_when_supports_case_values_and_type_tests`（覆盖 `Color?` 完备与非首 `null`、`Opt?` 混合 `Opt.A` / `is Opt.B -> o.v`、全 `is` 与 `else` 回退，单文件与项目双入口）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `nullable_when_copyable::` | **4/4 通过**（3.40s，含新增 `nullable_copyable_enum_when_supports_case_values_and_type_tests`）。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（38.71s）；`nullable_when.rs` 701、`subset/named_route/when.rs` 611、`build/when/nullable.rs` 586、`build/when.rs` 972、`nullable_when_copyable.rs` 242（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。

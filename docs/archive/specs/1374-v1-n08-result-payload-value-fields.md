# SPEC-1374：窄化 `Result` 载荷里的值类字段直接读取

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `r.error.v`、`r.success.c` 的原生准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `6b71f2fe2`（v1 合流分支） |
| 所属 Phase | 4 |
| 路线图 | [N08](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md)（保持 `v0.99`，不改文字） |

## 目标与边界

`when` 窄化后的 `Result` 载荷是值类时，直接读其标量字段与先绑定载荷再读等价，不再限定载荷必须是非泛型、整数字段、局部载体：

- 载体可以是局部、借用形参或 `own` 形参；载荷可以是具体化的泛型值类（`B<Int>`）；字段可以是任意内建标量与更深层值类字段。
- 只复制叶子，不移动载体；另一分支的资源仍由原有清理点释放。

### 改动清单

- `refine/subset/field/value_class.rs`：删除只覆盖个别形状的 `selected_result_value_field`、`borrowed_result_ok_int_field`，统一由 `value_projection` 的嵌套准入负责。
- `refine/display.rs`：删除因此无人调用的 `owned_local_result_*value_class*` 与 `ResultCarrierRead`，`owned_result_payload` 只保留 MoveOnly 载荷路径。

### 显式边界（未纳入本片）

- 载荷本身是 MoveOnly 类时的字段读取维持原有路径，未改动。

## 验收

- `narrowed_value_class_payloads_project_their_fields`：两种 case、三类载体与泛型载荷。
- `payload_field_reads_leave_the_carrier_cleanup_unchanged`：读取 `Ok` 字段后，`Err` 资源仍只析构一次。

## 本地实测

macOS arm64，LLVM 21.1.8。

| 验收项 | 目标与过滤器 | 实测结果 |
|---|---|---|
| 本片原生双入口回归 | `cargo test -p lang-cli --test native_cli -- text_field_reads::result_payload_value_field` | `2 passed; 0 failed` |
| 相邻原生回归 | 同一目标，过滤 `elvis nullable result_payload safe_ interpolat value_class string_field field_read result_error display` | `425 passed; 6 failed`，6 项在基点同样失败（见下） |
| 项目模式回归 | `cargo test -p lang-cli --test project_cli -- result_error_field conditional_resource interpolat display elvis nullable` | `35 passed; 0 failed` |
| codegen 单测 | `cargo test -p lang-codegen --lib -- refine_subset_tests elvis interpolat display text_copy field unit_lower nullable result_` | `1517 passed; 4 failed`；4 项都是断言旧拒绝边界的用例，更新后以 `unit_field_borrow nullable_nominal_field borrow_value_field owned_local_field_borrow boundaries` 重跑为 `93 passed; 0 failed` |
| 前端所有权 | `cargo test --no-fail-fast -p lang-frontend -- ownership interpolat drop` | `1222 passed; 1 failed`，该项影子对照在基点同样失败（见下） |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings` | `0 warnings` |

基点 `6b71f2fe2` 上已存在、本片未处理的失败：`equality_capability` 4 项（`L0161`）、`copyable_elvis_pure_expr_scalar_call_args_run_on_both_entries`、`canonical_result_does_not_use_generic_enum_success_admission`，以及前端 `k04_k06_early_return_from_nested_loop_drops_multiple_live_resources_cleanly`。

## 未运行项

- 全仓 `cargo test`、远端 Linux/macOS CI、ASan/LSan 与 `/usr/bin/leaks` 检查未运行。

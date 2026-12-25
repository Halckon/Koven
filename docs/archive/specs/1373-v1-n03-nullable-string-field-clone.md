# SPEC-1373：`owner.field?.clone()` 就地借用可空 `String` 字段

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `k.s?.clone() ?: "none"` 的借用、复制与归还时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `6b71f2fe2`（v1 合流分支） |
| 所属 Phase | 4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md)（保持 `v0.99`，不改文字） |

## 目标与边界

`String?` 字段上的 `?.clone()` 不再要求先绑定局部：接收者就地共享借用，存在时复制载荷，缺值时得到 null。字段借用在两条边汇合后归还，所有者之后仍可读取。

### 改动清单

- `refine/subset/scalar_text/safe_clone.rs`：从 `scalar_text.rs` 拆出 `?.clone()` 准入，新增可空字段接收者。
- `refine/build/scalar_text/safe_clone.rs`：接收者为字段时用 `borrowed_string_field_loan`，汇合后依次归还借用并重放父表达式的清理点。

### 显式边界（未纳入本片）

- 任务清单中的用户类 `k?.clone()`（自声明 `clone` 返回 `Int`）在基点已能编译运行，未作修改。

## 验收

- `nullable_string_fields_clone_without_moving_the_owner`：借用形参、两层字段与自有局部，存在/缺值两条边，所有者各析构一次。

## 本地实测

macOS arm64，LLVM 21.1.8。

| 验收项 | 目标与过滤器 | 实测结果 |
|---|---|---|
| 本片原生双入口回归 | `cargo test -p lang-cli --test native_cli -- text_field_reads::nullable_field_clone` | `1 passed; 0 failed` |
| 相邻原生回归 | 同一目标，过滤 `elvis nullable result_payload safe_ interpolat value_class string_field field_read result_error display` | `425 passed; 6 failed`，6 项在基点同样失败（见下） |
| 项目模式回归 | `cargo test -p lang-cli --test project_cli -- result_error_field conditional_resource interpolat display elvis nullable` | `35 passed; 0 failed` |
| codegen 单测 | `cargo test -p lang-codegen --lib -- refine_subset_tests elvis interpolat display text_copy field unit_lower nullable result_` | `1517 passed; 4 failed`；4 项都是断言旧拒绝边界的用例，更新后以 `unit_field_borrow nullable_nominal_field borrow_value_field owned_local_field_borrow boundaries` 重跑为 `93 passed; 0 failed` |
| 前端所有权 | `cargo test --no-fail-fast -p lang-frontend -- ownership interpolat drop` | `1222 passed; 1 failed`，该项影子对照在基点同样失败（见下） |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings` | `0 warnings` |

基点 `6b71f2fe2` 上已存在、本片未处理的失败：`equality_capability` 4 项（`L0161`）、`copyable_elvis_pure_expr_scalar_call_args_run_on_both_entries`、`canonical_result_does_not_use_generic_enum_success_admission`，以及前端 `k04_k06_early_return_from_nested_loop_drops_multiple_live_resources_cleanly`。

## 未运行项

- 全仓 `cargo test`、远端 Linux/macOS CI、ASan/LSan 与 `/usr/bin/leaks` 检查未运行。

# SPEC-1372：可空回退里的分支内调用与 `Unit?` 回退

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `u ?: fb()`、`x ?: (q(s) && s != "b")` 的惰性回退准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `6b71f2fe2`（v1 合流分支） |
| 所属 Phase | 4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md)（保持 `v0.99`，不改文字） |

## 目标与边界

Guide 09 规定 `?:` 右侧只在左侧为 null 时求值。本片补齐两类回退：

- `Unit?` 左侧配直接声明调用或 `println` 作回退，可用于语句、表达式体、返回与绑定位置。
- 标量回退里的调用可以转借外层的借用形参（`String`、类、容器），也可以带只在该分支内产生并释放的文本字面量。

准入条件是跳过回退不会留下清理差异：实参只能是标量读取、转借的借用形参，或分支内自产自销的文本。

### 改动清单

- `refine/elvis.rs`、`refine/build/expression/elvis.rs`：`copyable_value_join` 接受 `Unit` 载荷，两条边都交付零大小结果。
- `refine/elvis/call_args.rs`：新增 `unit_call_fallback`、`branch_local_argument`、`branch_local_text`；`scalar_call_arguments` 复用同一套标量实参判断。
- `refine/elvis/fallback.rs`：二元标量回退的调用实参先试分支内实参。

### 显式边界（未纳入本片）

- 回退会消费外部所有者（`u ?: take(k)`，`own k`）时两条边清理不对称，仍为 `UnsupportedNode`，由拒绝边界测试固定。
- 左侧为返回 `String?` 且以自有类局部作实参的调用（`nested(w) ?: "nil"`）未纳入；先绑定局部再回退可用。

## 验收

- `lazy_scalar_fallbacks_relend_borrowed_parameters`：回退只在缺值时执行，转借后调用方所有者仍只析构一次。
- `nullable_unit_falls_back_in_statement_and_value_positions`：左侧与回退各自最多求值一次。
- `owner_consuming_unit_fallback_stays_unsupported`：拒绝边界。

## 本地实测

macOS arm64，LLVM 21.1.8。

| 验收项 | 目标与过滤器 | 实测结果 |
|---|---|---|
| 本片原生双入口回归 | `cargo test -p lang-cli --test native_cli -- text_field_reads::elvis_branch_local_calls` | `3 passed; 0 failed` |
| 相邻原生回归 | 同一目标，过滤 `elvis nullable result_payload safe_ interpolat value_class string_field field_read result_error display` | `425 passed; 6 failed`，6 项在基点同样失败（见下） |
| 项目模式回归 | `cargo test -p lang-cli --test project_cli -- result_error_field conditional_resource interpolat display elvis nullable` | `35 passed; 0 failed` |
| codegen 单测 | `cargo test -p lang-codegen --lib -- refine_subset_tests elvis interpolat display text_copy field unit_lower nullable result_` | `1517 passed; 4 failed`；4 项都是断言旧拒绝边界的用例，更新后以 `unit_field_borrow nullable_nominal_field borrow_value_field owned_local_field_borrow boundaries` 重跑为 `93 passed; 0 failed` |
| 前端所有权 | `cargo test --no-fail-fast -p lang-frontend -- ownership interpolat drop` | `1222 passed; 1 failed`，该项影子对照在基点同样失败（见下） |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings` | `0 warnings` |

基点 `6b71f2fe2` 上已存在、本片未处理的失败：`equality_capability` 4 项（`L0161`）、`copyable_elvis_pure_expr_scalar_call_args_run_on_both_entries`、`canonical_result_does_not_use_generic_enum_success_admission`，以及前端 `k04_k06_early_return_from_nested_loop_drops_multiple_live_resources_cleanly`。

## 未运行项

- 全仓 `cargo test`、远端 Linux/macOS CI、ASan/LSan 与 `/usr/bin/leaks` 检查未运行。

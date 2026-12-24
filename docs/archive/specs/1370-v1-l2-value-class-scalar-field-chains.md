# SPEC-1370：值类与混合字段链里的标量字段直接读取

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `"${k.c}"`、`w.h.k.n`、`h.m.c` 一类字段链的原生准入与构造时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `6b71f2fe2`（v1 合流分支） |
| 所属 Phase | 4 |
| 路线图 | [L2](../../roadmap/by-stage.md) |
| 规范 | [Guide 04](../../guide/04-expressions-operators.md)（保持 `v0.99`，不改文字） |

## 目标与边界

前端已接受、原生此前报 `UnsupportedNode` 的字段读取改为就地读取叶子：

- `Char` 与浮点字段和整数、`Boolean` 字段走同一条值类投影准入，不再要求先绑定局部。
- `class → value class → 标量`、`value class → value class → 标量` 可任意多层，包括中间层是含 `String` 的 MoveOnly 值类。
- 读取只复制叶子标量，不复制、不移动任何中间层；所有者的清理点不变。

### 改动清单

- `refine/subset/field.rs`：`value_projection` 用统一的内建标量判断（补 `Char`），去掉浮点专用参数；嵌套接收者允许值类投影。
- `refine/subset/field/value_class.rs`：`value_class_field_admitted` 不再区分浮点。
- `refine/subset/heap.rs`：堆字段投影的接收者可以是能共享读取的字段链。
- `refine/build/value.rs`：接收者本身是 MoveOnly 聚合投影时走 `read_projected_field`，沿字段链借用并读叶子，不整体取出中间值。

- 旧单测 `optional_projection_stays_bounded_to_named_copyable_roots` 中的 `outer.row.point` 由拒绝改为正向执行用例 `nested_copyable_value_class_projects_its_optional_leaf`。

### 显式边界（未纳入本片）

- `RefBox`、`Rc` 里的字段链维持原有准入。
- 链中经过下标（`xs[0].a.s`）仍由前端报 `L0164`。

## 验收

- `value_class_scalar_fields_interpolate_directly`：局部、借用形参与函数返回位置的 `Char`/`Int`/`Double`/`Float` 字段读取。
- `class_owned_value_class_chain_reads_the_leaf_once`：三层混合链读取后所有者在作用域末尾恰好析构一次。

## 本地实测

macOS arm64，LLVM 21.1.8。

| 验收项 | 目标与过滤器 | 实测结果 |
|---|---|---|
| 本片原生双入口回归 | `cargo test -p lang-cli --test native_cli -- text_field_reads::value_field_reads` | `2 passed; 0 failed` |
| 相邻原生回归 | 同一目标，过滤 `elvis nullable result_payload safe_ interpolat value_class string_field field_read result_error display` | `425 passed; 6 failed`，6 项在基点同样失败（见下） |
| 项目模式回归 | `cargo test -p lang-cli --test project_cli -- result_error_field conditional_resource interpolat display elvis nullable` | `35 passed; 0 failed` |
| codegen 单测 | `cargo test -p lang-codegen --lib -- refine_subset_tests elvis interpolat display text_copy field unit_lower nullable result_` | `1517 passed; 4 failed`；4 项都是断言旧拒绝边界的用例，更新后以 `unit_field_borrow nullable_nominal_field borrow_value_field owned_local_field_borrow boundaries` 重跑为 `93 passed; 0 failed` |
| 前端所有权 | `cargo test --no-fail-fast -p lang-frontend -- ownership interpolat drop` | `1222 passed; 1 failed`，该项影子对照在基点同样失败（见下） |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings` | `0 warnings` |

基点 `6b71f2fe2` 上已存在、本片未处理的失败：`equality_capability` 4 项（`L0161`）、`copyable_elvis_pure_expr_scalar_call_args_run_on_both_entries`、`canonical_result_does_not_use_generic_enum_success_admission`，以及前端 `k04_k06_early_return_from_nested_loop_drops_multiple_live_resources_cleanly`。

## 未运行项

- 全仓 `cargo test`、远端 Linux/macOS CI、ASan/LSan 与 `/usr/bin/leaks` 检查未运行。

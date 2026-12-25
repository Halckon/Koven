# SPEC-1371：字段链里的 `String` 借给插值与同步调用

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `"${r.label.text}"`、`println(r.label.text)` 与临时父对象字段插值的借用和清理时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `6b71f2fe2`（v1 合流分支） |
| 所属 Phase | 3、4 |
| 路线图 | [L2](../../roadmap/by-stage.md) |
| 规范 | [Guide 04](../../guide/04-expressions-operators.md)（保持 `v0.99`，不改文字） |

## 目标与边界

Guide 04 规定插值以 Borrow 方式读取每个操作数，操作数里的临时值在整个字符串拼好后释放。本片让字段链满足同一规则：

- 插值操作数可以是任意多层的类/值类字段链，根可以是借用形参、`inout` 形参、`own` 形参、自有局部、`this`，以及 `if (x != null)` 分支内的可空形参与局部。
- 根是一次调用产生的临时父对象（`"${mk().a.s}"`）时，父对象只求值一次，在整个字符串拼好后释放；后续片段提前跳转时随跳转释放。
- 自有局部、`own` 形参与自有值类的 `String` 字段可直接借给一次同步调用（`println(r.label.text)`）。前端必须已为该精确路径登记共享借用。

### 改动清单

- `lang-frontend` `ownership_checking/compilation_unit/dataflow/drop_planner/{expression,field_read}.rs`：插值操作数借用临时父对象的 MoveOnly 字段时，此前没有为父对象登记任何析构事实；新增 `interpolated_temporary`，让父对象与普通插值临时值走同一条登记与释放路径。Copyable 字段仍沿用读取后立即清理的规则。
- `refine/field_operand.rs`：`shared_nominal_field` 逐层核对字段所有者；`readable_owner` 收口可读的具名所有者；`field_chain_temporary` 识别临时父对象。
- `refine/subset/callable/shared_field_argument.rs`、`arguments.rs`：新增 `nested_local_string_argument` 与 `interpolated_string_field`；含控制转移的调用、lambda 体与返回借用的调用仍不准入。
- `refine/subset/expression.rs`：`String` 插值操作数改走 `interpolated_string_field`。
- `refine/build/interpolation.rs`：新增 `temporary_field_loan`，父对象求值并登记后逐层借用叶子。

旧的「仍未实现」断言随准入更新：`unit_field_borrow_lends_nested_inline_and_owned_parameter_fields` 改为验证并执行；`owned_local_field_borrow_distinguishes_siblings_from_unclosed_projections` 与 `borrow_value_field_owned_generic_nested_boundaries` 保留仍未实现的形状。

构造端复用已有的 `SharedFieldLoan`/`SharedHeapFieldLoan`/`BorrowEnd`，未放宽 verifier。

### 显式边界（未纳入本片）

- 借用形参为值类时，把 `Holder<String>.text` 或 `outer.inner.text` 直接传给调用仍为 `UnsupportedNode`（插值读取可用）；在 lambda 体内、或借用需延续到调用之后的读取同样未实现。
- 可空局部经提前返回收窄（`if (a == null) { return }` 之后读 `a.s`）仍为 `UnsupportedNode`，由拒绝边界测试固定。
- 字段级判空（`if (b.a != null) { b.a.s }`）由前端报 `L0165`；经安全调用读 MoveOnly 字段报 `L0175`，均是语言规则。

## 验收

- `nested_string_fields_are_borrowed_in_place`、`every_named_owner_kind_lends_its_string_field`：各类根与多层字段的输出。
- `field_loans_do_not_move_or_repeat_owner_drops`：借用不移动所有者，析构各一次且顺序不变。
- `temporary_parents_are_evaluated_once_and_retired_before_output`：临时父对象各求值一次，在 `println` 输出前按逆序释放。
- `abandoned_interpolation_retires_the_temporary_parent`：后续片段提前返回时父对象仍恰好析构一次。
- `early_return_narrowed_local_field_stays_unsupported`：拒绝边界。

## 本地实测

macOS arm64，LLVM 21.1.8。

| 验收项 | 目标与过滤器 | 实测结果 |
|---|---|---|
| 本片原生双入口回归 | `cargo test -p lang-cli --test native_cli -- text_field_reads::nested_string_field` | `6 passed; 0 failed` |
| 相邻原生回归 | 同一目标，过滤 `elvis nullable result_payload safe_ interpolat value_class string_field field_read result_error display` | `425 passed; 6 failed`，6 项在基点同样失败（见下） |
| 项目模式回归 | `cargo test -p lang-cli --test project_cli -- result_error_field conditional_resource interpolat display elvis nullable` | `35 passed; 0 failed` |
| codegen 单测 | `cargo test -p lang-codegen --lib -- refine_subset_tests elvis interpolat display text_copy field unit_lower nullable result_` | `1517 passed; 4 failed`；4 项都是断言旧拒绝边界的用例，更新后以 `unit_field_borrow nullable_nominal_field borrow_value_field owned_local_field_borrow boundaries` 重跑为 `93 passed; 0 failed` |
| 前端所有权 | `cargo test --no-fail-fast -p lang-frontend -- ownership interpolat drop` | `1222 passed; 1 failed`，该项影子对照在基点同样失败（见下） |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings` | `0 warnings` |

基点 `6b71f2fe2` 上已存在、本片未处理的失败：`equality_capability` 4 项（`L0161`）、`copyable_elvis_pure_expr_scalar_call_args_run_on_both_entries`、`canonical_result_does_not_use_generic_enum_success_admission`，以及前端 `k04_k06_early_return_from_nested_loop_drops_multiple_live_resources_cleanly`。

## 未运行项

- 全仓 `cargo test`、远端 Linux/macOS CI、ASan/LSan 与 `/usr/bin/leaks` 检查未运行。

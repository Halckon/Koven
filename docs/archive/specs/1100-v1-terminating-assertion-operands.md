# SPEC-1100：非空断言操作数提前退出

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对断言操作数没有正常后继的路径 · **唯一真源**：本片范围与实际验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `main@358a87e98`，接续 `6cec3a71d` 的 [SPEC-1095](../../archive/specs/1095-nullable-unit-assertion.md) |
| 所属 Phase | 4、5 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 06](../../guide/06-blocks-control-flow.md)、[Guide 09](../../guide/09-nullability-errors.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md) |

## 范围

`xs[return]!!` 中的下标离开函数时并未读取元素。
[前端](../../../crates/lang-frontend/src/ownership_checking/compilation_unit/dataflow/non_null_assertion.rs)
只为存在正常后继的操作数发布成功提取计划。后端应复用操作数的完成性和退出清理，
不在已退出的路径上索取取值计划。有正常后继的断言仍须核对类型与所有权计划。

## 验收

先用具名局部、共享形参与分组下标复现。两种入口核对已执行的副作用、资源析构及调用方后续。
在 SSA 中确认下标和断言均不可达，保留正常取值、越界、空值和不可移出的对照。

## 实现与复验

- 基点编译器 SHA-256 前缀 `a01d451d6974`。局部列表原例（源码 SHA-256 前缀 `2f2d08f535ac`）
  在原生运行时报 MissingFact，共享形参原例（`07a71b5e161f`）报 UnsupportedNode。
  两份程序的单文件和项目检查均通过，原生运行分别退出 2 和 1。
- [校验](../../../crates/lang-codegen/src/ssa/refine/subset/heap.rs)先核对操作数来源和可空类型，
  在前端确认操作数没有正常后继时按原规则检查该操作数。其他情况仍要求同一次提取的所有权计划。
  [构造](../../../crates/lang-codegen/src/ssa/refine/build/aggregate_value.rs)完成操作数自身求值，
  在原有终止边结束清理，跳过本次断言的判空与取值。
- [SSA 测试](../../../crates/lang-codegen/src/ssa/refine_subset_tests/routing/nullable_scalar_field.rs)
  的 `xs[return 7]!!` 从 UnsupportedNode 转为成功，验证无元素位置、无提取、直接返回并可渲染 LLVM。
  [原生测试](../../../crates/lang-cli/tests/native_cli/element_place_internal_errors.rs)另验作用域内的资源只析构一次，
  借入的列表仍由调用方持有，循环跳转不执行后续读取，调用实参提前返回时不会派发。

macOS arm64、LLVM 21，使用 `cargo test --offline --locked` 定向复跑。

| 验收项 | 测试入口 | 实测结果 |
|---|---|---|
| 断言、空值、调用与后续清理 | `lang-cli --test native_cli` 的 `nullable_element_assertion_`、`non_null_assertion_respects_loop_exits`、`nullable_unit_assertion_`、`copyable_element_assertion_`、`null_only_assertion::` | 12 项通过，无失败或忽略 |
| SSA、LLVM、主体现有拒例 | `lang-codegen --lib` 的 `nullable_scalar_field::`、`non_null_assertion_`、`null_only_assertion`、`bang_bang`、`original_nullable_named_borrow` | 28 项通过，无失败或忽略 |
| 12 组单文件及项目对照 | 同一份源码分别走 `check` 和 `run` | 两入口各 10 组正常运行。索引中的 error 以 134 中止，保留原消息和位置。前序临时字符串为 clone 结果的借入实参仍在构建时报 UnsupportedNode，单文件为 2，项目为 1 |

最后一类去掉断言、将第二实参改为直接 return 仍会被拒绝。字面量、具名字符串和普通工厂返回值作前序实参的单文件对照均通过。未运行全量或 Linux 门禁。

独立复核另验前序自有与借入实参、临时接收者、嵌套调用和循环内外资源的逆序析构。
`Nothing?` 的可达断言仍在原位置中止。若元素是 MoveOnly，去掉断言后裸下标
`xs[return]` 也在构建期间失败，属独立的下标准入问题。

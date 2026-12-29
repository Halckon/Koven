# SPEC-1567：闭包的转交、捕获与结果字段

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对函数转交另一次调用返回的闭包、`move` 闭包捕获另一个闭包，或函数值结果直接取字段如何原生生成时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | [SPEC-1562](1562-v1-closure-delivery.md)、[SPEC-1523](1523-v1-accepted-source-lowering.md) |
| 所属 Phase | 3、4 |
| 路线图 | [N04](../../roadmap/by-stage.md) |
| 规范 | [Guide 07](../../guide/07-calls-lambdas-closures.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md)；不改语言语义 |
| 布局依据 | [ADR-0009](../../adr/accepted/0009-concrete-closure-internal-abi.md)、[ADR-0034](../../adr/accepted/0034-refine-closures-and-callable-views.md) |

SPEC-1562 留下的 3 种写法：前端接受，原生生成报 `UnsupportedNode`。

## 决定

- **转交**：`fun via(): () -> Int = mk(3)`。返回摘要的来源可以是一次调用，布局就是那个工厂的布局；多级转交逐轮求出。
  互相转交而没有 lambda 的函数始终没有摘要，照旧拒绝。
- **捕获另一个闭包**：`val g = move { f() + 1 }`。函数类型不含环境布局，所以布局取自 `f` 的初始化式：同一函数内的 lambda、
  函数引用，或工厂调用。`f` 须是 `val`；可变绑定没有唯一布局。函数类型的形参与结果不限，可捕获多个，也可多层嵌套。
  每次调用只借出内层闭包，外层析构时内层环境析构一次。
- **布局次序**：工厂先于捕获其结果的函数求出布局，与声明次序无关；没有这类依赖的程序次序不变。
- **结果取字段**：`f(k).n`、`f()?.n`。函数值返回的自有临时值与声明函数的结果同样处理，读出字段后析构父对象。

不需要新的 SSA 形状或 callable ABI；SSA 验证器没有放宽。

## 仍不支持

以下写法前端接受，原生生成报 `UnsupportedNode`：

- 按条件返回两种布局的闭包（ADR-0034 延后项），以及两处 `return` 交付同一工厂的不同调用：
  `if (n > 0) mk(1) else mk(2)`，改为 `mk(if (n > 0) 1 else 2)`；
- 返回的闭包自身带函数类型形参；
- 共享捕获另一个闭包：`val g = { f() + 1 }`，改用 `move`；
- 移入另一个闭包的函数值来自 `var`；
- 从未调用的 `move` 闭包捕获带 `deinit` 的对象：`val f = move { k.n }`，之后不使用 `f`（原有缺口）；
- 调用结果的字段再调用方法并作实参：`println(mk(4).n.toString())`，声明函数同样如此（原有缺口）。

## 验收

`native_cli closure_delivery` 新增 5 例，均跑两个原生入口：每项一例，另有 `?` 放弃内层调用与 `var` 反例。
用 `deinit` 输出核对析构次序与只求值一次，含提前返回、`continue`、`break`、泛型函数与工厂后声明。

## 本地实测

macOS arm64；两片合并实测，只选相关用例，其余交给 PR 的 CI；Linux 与 `frozen_project_routes` 未运行。

- `lang-frontend` 全部测试目标：5003 通过，1 失败，31 忽略（原有）。失败的 `result_rhs_complement_keeps_adjacent_rejections`
  在基点 `382b9b483` 上同样失败：程序仍被拒绝，只是诊断从 L0113 变成 L0165。
- `lang-codegen --lib`（`loan-observation-test-support`）：4632 通过，6 失败。其中 1 条是断言旧拒绝的
  `owned_pointer_capture_does_not_guess_storage_from_the_function_type`，改正后所在模块 129 例通过，全量未再重跑；其余 5 条即
  [SPEC-1564](1564-v1-exit-joins-and-case-payloads.md) 所列，基点同样失败。
- `native_cli` 相关过滤 877 例、`project_cli` 相关过滤 83 例、`borrow_cursor_cli` 11 例通过，忽略 9 例（原有）。
- `phase2_replay` 971 例、clippy、`cargo fmt --check`、`check_docs.py`、`check_known_limitations.py`、`check_rust_sizes.py` 通过。
- `closure_delivery` 13 个正例的 `leaks --atExit`：0 泄漏。

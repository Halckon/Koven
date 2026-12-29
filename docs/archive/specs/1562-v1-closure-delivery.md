# SPEC-1562：闭包与函数值的交付

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 lambda 块尾、函数值的可空结果与形参、直接调用返回的闭包，或方法返回闭包如何原生生成时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `299b03660`（[SPEC-1523](1523-v1-accepted-source-lowering.md)）与 [SPEC-1560](1560-v1-single-nullable-layout.md) |
| 所属 Phase | 3、4 |
| 路线图 | [N04](../../roadmap/by-stage.md) |
| 规范 | [Guide 04](../../guide/04-expressions-operators.md)（后缀 `()` 左结合、可连续）、[Guide 07](../../guide/07-calls-lambdas-closures.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md)；不改语言语义 |
| 布局依据 | [ADR-0009](../../adr/accepted/0009-concrete-closure-internal-abi.md)、[ADR-0034](../../adr/accepted/0034-refine-closures-and-callable-views.md) |

## 问题

[已知限制](../../tutorials/known-limitations.md)“闭包与函数值”一节的 6 种写法，前端接受，原生生成以 `UnsupportedNode` 拒绝：

1. lambda 块尾的名称是堆局部：`{ x -> val y = "c${x}"; y }`；
2. 函数值的可空结果直接接 Elvis：`f() ?: -1`；
3. 函数值带 `String?` 形参；
4. 直接调用返回的闭包：`add(1)(2)`；
5. 方法返回闭包；
6. 返回的闭包里插值捕获对象的 `String` 字段。

## 决定

6 条都有规范依据，原因分别是旧的窄准入，不需要新的 SSA 形状或 callable ABI：

- **块尾与签名**。lambda 签名规划不再检查 MoveOnly 块尾的写法。能否移出由前端的移动检查决定，如何生成由 Refine 准入决定；
  规划处另留一份更窄的判断只会漏掉合法写法。形参与结果按普通值类型判定，含内联可空。
- **`when` 判空**。lambda 形参（含隐式 `it`）与函数形参一样可作可空 `when` 的主体。
- **Elvis 左侧**。会返回的函数值调用与声明函数的调用同样处理：结果是自有临时值，只求值一次。
- **直接调用返回的闭包**。被调用者先于实参求值一次，作为自有临时值持有到该次调用返回，再析构；实参提前离开时调用不发生，
  由那次跳转析构。前端对任意返回函数值的函数或方法调用都登记这个临时值，带括号时以括号表达式标识。
  原先只有单个 `Int` 实参、独立 `val` 初始化等固定形状有登记，其余写法没有析构事实。
- **方法返回闭包**。返回来源摘要按已解析的目标查签名，因此类、值类、枚举、`object`、companion、接口默认方法与委托的方法同函数一致。
- **捕获对象的字段**。插值可就地借用 lambda 捕获的所有者的字段，不移出环境。

SSA 验证器没有放宽：以上都由已有指令表达，析构次序与唯一性仍由原规则检查。

原有的单一形状准入（`refine/subset/callable/factory_callee.rs` 与前端 `drop_planner/factory_callee.rs`）被通用规则取代，
它接受的写法结果不变；断言“其他形状没有析构事实”的用例改为核对新的登记位置。

结果是借用值的函数值调用不登记被调用者：借用须比这次调用活得更久，不能在返回时析构来源。

## 仍不支持

以下写法前端接受，原生生成报 `UnsupportedNode`：

- 一个函数或方法按条件返回两种不同布局的闭包（ADR-0034 延后项）；
- 函数直接交付另一次调用返回的闭包：`fun via(): () -> Int = mk(3)`；
- `move` 闭包再捕获另一个闭包：`val g = move { f() + 1 }`；
- 返回的闭包自身带函数类型形参：`fun w(own p: P): (() -> Int) -> Int = move { f -> f() + p.n }`；
- 函数值调用的 MoveOnly 结果直接取字段：`f(k).n`、`f()?.n`（[SPEC-1523](1523-v1-accepted-source-lowering.md) 已记录），先写 `val p = f(k)`。

## 验收

- `native_cli closure_delivery`（10 例，均跑两个原生入口）：上面每项一到两例，用 `deinit` 输出核对析构次序与只求值一次，
  含提前返回、`break`、`?` 放弃调用，循环内重复调用，以及一条仍须拒绝的两种布局反例。
- 前端 `factory_callee_retirement`：四种写法的被调用者都恰好在自己的那次调用返回时析构一次。
- `refine_closure_tests::callable_control`：外层还有运算时，环境恰好分配并释放一次。

## 本地实测

macOS arm64；只选相关用例，其余交给 PR 的 CI。

| 检查 | 结果 |
|---|---|
| 旧编译器运行 `closure_delivery` 的 9 个正例 | 全部以 `UnsupportedNode` 失败；新编译器全部通过 |
| `lang-frontend` 全部测试目标 | 4994 过，0 败，31 忽略（原有） |
| `lang-codegen --lib`：`ssa::` | 3340 过，0 败，132 忽略（原有） |
| `lang-codegen --lib` 其余闭包、callable、lambda、Elvis 用例 | 25 过，0 败 |
| `lang-cli --test native_cli`：闭包、lambda、callable、Elvis、可空等相关用例 | 531 过，5 忽略（原有）；1 败为本片反例的断言写错，见下 |
| `lang-cli --test project_cli`：闭包与 callable 相关用例 | 17 过，0 败 |
| 全仓 400 个带 `main` 的 `.ko` 新旧对照 | 退出码、诊断与输出全部一致 |
| 9 个正例的 `leaks --atExit` | 0 泄漏 |
| `scripts/check_known_limitations.py` | 16 条仍复现；本片解除的 6 条已删除 |

本机磁盘不足，以下未复跑，留给 PR 的 CI：

- 反例 `closures_with_two_layouts_stay_outside` 改正断言后（项目入口失败时退出码为 1，原断言写成 2；实际诊断已用 `kovenc` 在两个入口核对）；
- clippy。首次运行报出一处未用导入与一处可合并的 `if`，已改；因 `lang-codegen` 未通过，`lang-cli` 尚未检查到；
- 全量 native 测试、Linux，以及 `frozen_project_routes` 的工厂用例（默认不编译或标为忽略，本次没有运行）。

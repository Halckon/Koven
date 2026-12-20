# SPEC-1084：移动闭包的共享 Unit 实参

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：检查移动捕获与同步实参借用时 · **唯一真源**：本片范围与验收记录

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `main@c073a0695`，复用合流提交 `2ffd9d101` |
| 所属 Phase | 4、5 |
| 路线图 | [N04](../../roadmap/by-stage.md) |
| 规范 | [Guide 07](../../guide/07-calls-lambdas-closures.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md)、[ADR-0009](../../adr/accepted/0009-concrete-closure-internal-abi.md) |

## 范围

接续 SPEC-1062 与 SPEC-1077。移动闭包拥有其捕获的快照，调用时仍可同步借入 Unit。
复用既有闭包布局、共享参数与临时值清理。仅在普通具名闭包调用的求值和实参借用可验证时放行。
不改变闭包逃逸、函数值存储、线程交付、inout 或 Unit 返回的约定。

## 验收

原有拒绝样例先复现失败。用相同源码逐一验证单文件和项目入口，观察下标读取与实参副作用、
重复调用、借用同一闭包作实参和提前退出。核实捕获资源只在闭包退出时析构一次。
SSA 验证共享借用及分支合流后的环境身份，保留按值 Unit 与其他既有负例。

## 实现与复验

[闭包布局](../../../crates/lang-codegen/src/ssa/unit_lower/closure/layout.rs)按原形参模式建立共享 loan。
捕获环境的所有权不改变 Unit 的参数表示。调用仍须有真实的实参完成与派发事实。

| 目标 | 结果 |
|---|---|
| [原生用例](../../../crates/lang-cli/tests/native_cli/collection_algorithms.rs) | 两份原始程序在旧候选中通过检查，原生运行报 UnsupportedNode。去除布局处的额外限制后，两个入口均执行成功。另以显式与隐式移动函数类型核对四份源码，共八次原生运行符合期望。 |
| [SSA 与 LLVM](../../../crates/lang-codegen/src/ssa/guarded_capture_unit_retirement_tests/callable_slots.rs) | 直接与条件实参均通过 verifier 和 LLVM 渲染。调用只接收一个 Unit 借用，随后恰好析构一次实际调用的环境。 |
| [构造与目标文件](../../../crates/lang-codegen/src/native/unit_tests.rs) | 独立复核发现原有两处拒绝断言已不成立，定向复跑均失败。原空体闭包与跨文件 Unit 借用现作为成功对照，独占捕获保留 UnsupportedSource、输入排列、原文件字节及临时文件清理断言。三项复跑均通过。 |

本机 macOS arm64 定向验证。闭包自身的按值传递与逃逸存储不在本片内。

# SPEC-1077：同步函数值的按值 Unit 参数

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：检查函数值实参交付和提前返回时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `main@c073a06954da56174d26c2ce40f44c3f9e2bc463`，复用 `c423cd9c1` |
| 所属 Phase | 4、5 |
| 路线图 | [N04](../../roadmap/by-stage.md) |
| 规范 | [Guide 07](../../guide/07-calls-lambdas-closures.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md)、[Guide 11](../../guide/11-copyability-layout-construction.md) |

## 范围

接续 SPEC-1062，仅处理普通同步函数值的按值 `Unit` 参数。直接函数、共享 `Unit` 和可空
`Unit?` 参数已各有求值与存储路径，复用现有调用描述、函数签名、实参完成与可派发事实。
按源码次序求值每个实参，正常返回后才交付结果。若某实参提前退出，不能执行其后的实参或函数体。

复用已有普通、借用及移动闭包的调用布局，不改变捕获、销毁、逃逸及存储规则。
保留 `inout`、移动闭包接收共享 Unit、一般聚合布局和其他模式边界。不建立新的对外 ABI。
如果既有路径无法提供完整的签名与实参证明，应保留有位置的明确拒绝。

## 验收

复用仓外四份已有样例。普通 lambda 的按值参数读顺序集合下标所得的 Unit，
另以第一实参提前退出、混合共享与按值实参的前后退出分别对照。核对单文件与项目的检查、
输出、边界中止和释放顺序，比较直接函数、原有共享参数与可空参数。
核对含环境指针和无环境指针两种间接调用。显式 SSA Unit 返回值继续拒绝。

## 实现与边界

[实参完成判定](../../../crates/lang-codegen/src/ssa/refine/unit_argument.rs)在函数值调用中核实
Unit 实参类型和前端发布的求值完成事实。遇到提前退出时，
[调用准入](../../../crates/lang-codegen/src/ssa/refine/subset/callable.rs)只要求已执行的前缀。
保留实参求值次序及原有的闭包形成规则。

[LLVM 布局](../../../crates/lang-codegen/src/llvm/layout.rs)为内部间接调用的按值参数查找已登记的存储类型。
与直接调用一样，Unit 参数有一个零大小的空结构体槽。返回 Unit 仍无 SSA 结果，对应 LLVM void。
未扩大普通聚合字段或 shared payload 的存储准入。

## 复验记录

- 三个原生用例在旧版均报 UnsupportedNode。前缀求值接通后，提前退出用例成功，正常调用仍报
  LLVM 不支持该值类型。[布局测试](../../../crates/lang-codegen/src/llvm/unit_storage_tests.rs)分别证明
  原直接函数成功而间接调用失败。修正参数表示后，Unit 存储和闭包代码生成定向 23 项通过，
  保留显式 SSA Unit 返回值的拒绝。
- [原生回归](../../../crates/lang-cli/tests/native_cli/collection_algorithms.rs)与相邻测试 26 项通过，
  覆盖顶层函数引用、函数值经共享形参转交、获取顺序集合元素、提前退出和移动闭包的资源生命周期。
  移动闭包接收共享 Unit 的既有拒绝仍有独立用例。
- 在单文件、项目入口各核对 12 份对照程序，共 48 次检查与运行符合预期。
  另复用四份按值 Unit 函数值程序，从原生构建失败改为双入口运行正常。
  共享 Unit、可空 Unit 的原有正例和移动闭包的共享实参拒绝均保留。未执行本地全量测试。
- 独立复核以宽整数夹在两个 Unit 间，核对带环境闭包和函数引用的参数位置。两入口的
  共享转交、分组、连续调用与多处提前退出符合预期。越界先于函数体中止，
  移动资源只析构一次，inout Unit 的负例仍拒绝。
  本机格式、lang-codegen 与 lang-cli 的定向 Clippy 通过。

# SPEC-1071：可空标量的嵌套 Elvis 回退

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：检查安全访问与可恢复转换的短路组合时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `main@c073a06954da56174d26c2ce40f44c3f9e2bc463`，复用 `c424c9457` |
| 所属 Phase | 4、5 |
| 路线图 | [N03、L20](../../roadmap/by-stage.md) |
| 规范 | [Guide 04](../../guide/04-expressions-operators.md)、[Guide 09](../../guide/09-nullability-errors.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md) |

## 范围

复用 SPEC-1059 的临时父对象安全读取和 SPEC-1060 的可空转换。左侧已经支持可空标量
判空，右侧是结果类型相同的标量 Elvis 时，核查两侧现有准入、求值与清理事实。
外层取到非空值时不求值右侧，空值时只执行所选路径。表达式体函数原可用的形参
可用于同一 Elvis 右链中的下一次判空。保留已有 MoveOnly 和未经证明的
写入、借用及提前退出边界。只修复现有表达式组合，不新增语言规则或 ABI。

## 验收

用临时父对象字段、返回可空整数的函数及可空浮点转整数的组合复现。对比提取为单独函数、
直接使用字面量和嵌套回退三种写法。核查两个入口中的非空、零值、内层成功和双空回退，
覆盖括号、调用次数与析构顺序。原有负例应保留结构化诊断。

## 实现与边界

[Elvis 准入](../../../crates/lang-codegen/src/ssa/refine/elvis.rs)沿用原有判空、取值和合流。
当正常返回的内层 Elvis 与外层同为一种标量，
[操作数核查](../../../crates/lang-codegen/src/ssa/refine/elvis/position.rs)确认内层左侧可按需读取，
各层仍须独立满足原有形状限制。形参只能沿表达式体返回值的右链和透明括号参与判空。

未接通显式 return 中的形参右链、嵌在算术实参中的形参右链、内层修改外部位置或消费外部资源。
仍允许已有的操作数提前退出，不将内层回退表达式任意提前返回纳入本片。

## 复验记录

- 单文件与项目复用同一份源码。修复前原例通过检查，运行在原生构建处报告 UnsupportedNode，
  提取函数和使用字面量的对照可运行。修复后原例、提取函数与字面量输出相同。
- [原生回归](../../../crates/lang-cli/tests/native_cli/nullable_elvis.rs)的 `nullable_elvis::` 30 项通过。
  仓外 27 组程序共 54 次双入口构建与运行符合预期，每个入口各有 15 个正常程序、
  11 个 UnsupportedNode 拒绝及 1 个 L0084 拒绝。
- 独立复核以固定 CLI 验证多重括号、Boolean 与 Char、参数与转换交错的短路、
  父子析构和提取函数前后的输出一致性。实参位置及深层写入、回退早退仍被拒绝。
- [SSA 转换回归](../../../crates/lang-codegen/src/ssa/checked_integer_conversion_tests.rs)与相邻
  `lang-codegen --lib elvis` 共 16 项通过。两组 Cargo 测试均无失败或忽略，未执行本地全量测试。

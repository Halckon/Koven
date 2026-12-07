# SPEC-0897：相等运算的 Equatable 准入

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护 `==`/`!=` 的操作数类型检查 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2 |
| 语言规范 | [Guide 03 运算符与值语义能力](../../guide/03-types-generics.md) |
| 前置 Spec | [SPEC-0896](0896-equatable-bound.md) |
| 路线图 | L1 |

## 背景

Guide 03 规定 `==`/`!=` 只接受满足 Equatable 的同型操作数或与 `Nothing?` 比较，普通 `class` 的 `==` 是 L0085；
未约束的 `T` 不得假设满足任何能力。现状两者都被接受并原生运行（SPEC-0896 验收时发现）。本片按现行 Guide 补齐，
不改语言规范。

## 范围

compilation-unit 类型检查在相等运算两侧都不是 `null` 字面量时，若操作数类型确定不满足 Equatable，报 L0085：
普通 `class`、无 `Equatable`/`Hashable` 上界的类型参数、`Rc`、`Map`/`MutableMap`、函数类型，以及它们的可空形式。

## 非目标

只拒绝确定的否定情形：Guide 表中其余 Equatable 类型维持现状，不因原生 `==` 尚未接通而在此拒绝。
旧单文件 checker（仅测试编译，E2 退役中）不同步。`Comparable` bound 另行处理。

## 验收

- `native_cli::equality_capability`：普通 class 的 `==`/`!=`、未约束与 `Copyable` 上界 `T` 的 `==` 报 L0085；
  可空 class 与 `null` 比较、值类、`<T : Equatable>` 在两个原生入口输出不变。

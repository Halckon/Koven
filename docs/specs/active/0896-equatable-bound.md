# SPEC-0896：Equatable 泛型上界

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护 `<T : Equatable>` 与值语义能力 bound · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2 |
| 语言规范 | [Guide 03 值语义能力与泛型 bound](../../guide/03-types-generics.md) |
| 启用账本 | [v0.66](../../archive/migrations/v0.66-enablement.md) |
| 前置 Spec | [SPEC-0895](0895-koven-concurrent-package.md) |
| 路线图 | L1、S3 |

## 背景

Guide 03 允许 `<T : Equatable>`，编译器却报 L0080（名称未解析）；这阻塞 S3 的 `contains`/`indexOf`。
用户于 2026-12-07 裁定：不满足时复用 L0161；本片只交付 Equatable 上界。`contains`/`indexOf`
的 Kotlin 接收者写法需要新的“返回普通值的可信 List/View 扩展”机制（现有机制只接受产出 View 的扩展，
并经 F6 `extension_binding_kernel` 准入），另立切片，不冻结非 Kotlin 的函数写法。

## 范围

- 预声明能力 `Equatable`，追加在标准符号表末尾，既有符号编号不变；LSP 补全同步。
- 满足判定取 Guide 03 表的保守原生子集：内建整数、Boolean、Char、String、Unit、Float、Double、
  IntRange、LongRange；带 `Equatable` 或 `Hashable` 上界的类型参数；已支持的 Hashable 结构类型
  （值类、枚举）。表中其余类型（顺序容器、`Box`、可空）在原生 `==` 接通前被保守拒绝。
- 调用、构造、显式类型实参与签名中的不满足均报 L0161（消息指明 Equatable）。
- Guide 03：bound 规则与值语义能力小节统一，诊断表登记 L0161。

## 非目标

- `Comparable` bound；拒绝未约束 `T` 或普通 class 上的 `==`（现状均被接受，与 Guide 03 的 L0085 不符，
  归 L1 后续切片）。
- `contains`/`indexOf` 等集合算法（S3）。

## 验收

- `range_project_cli::equatable_bound::user_equatable_bound_accepts_equatable_arguments_and_rejects_classes`：
  Int、String、值类原生输出 `true false true`；普通 class 实参报 L0161。
- `type_checking::tests` 标准符号表断言含 `Equatable`。

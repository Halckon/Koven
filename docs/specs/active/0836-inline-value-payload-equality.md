# SPEC-0836：含内联值类载荷的 Copyable 枚举等值

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：维护内联枚举载荷的普通等值时 · **唯一真源**：本片实施与验收，语言语义以 Guide 为准

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4 |
| 前置 Spec | [SPEC-0826](0826-enum-value-display-interpolation.md)、[SPEC-0829](0829-copyable-enum-inline-value-map-keys.md)、[SPEC-0834](0834-copyable-enum-value-equality.md) |
| 路线图 | [L1](../../roadmap/by-stage.md#p3-语言增量) |
| 语言规范 | [Guide 03 值语义能力](../../guide/03-types-generics.md#值语义能力) |

## 合同

普通 `==`／`!=` 复用既有的非泛型 Copyable 枚举内联值类布局。先确认两个
操作数的活动标签相同，再对这一变体的内联值类按声明顺序使用既有字段等值计划。
一层值类载荷的直接字段沿既有整数、Boolean、Char、Float、Double 和整数 Range 等值计划。
整数 Range 按升序元素序列比较，浮点保留 IEEE 比较。显式 Unit 字段的内联聚合受现有
原生布局约束，无载荷变体继续只比较标签。Hashable 沿既有独立的 Map 准入。

## 验收

- 保留一份内联值类枚举普通等值的同源基线红证，分别验证单文件和项目入口。
- 候选覆盖不同标签、同标签字段差异、整数 Range 序列等值与空序列、左后右各求值一次，
  并验证实际支持的零大小与浮点字段。旧定向回归保留既有作用域。
- macOS 与固定 Linux 各通过 8 项普通原生回归。相同七份源码的 28 条公开命令逐项对账，
  两组等值由后端拒绝转为双入口成功，两组布局正例及三组边界结果与基线相同。
  SSA 定向复用标签正边及 Range 比较操作。正式候选 CI 与 sanitizer 待验。

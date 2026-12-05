# SPEC-0814：Copyable value class 结构等值

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：核对 value class 的结构比较及原始 p35 · **唯一真源**：本片范围及验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 基点 | `7af9d2a828535a4f8a2a589b580b6a7d88ea18a1`，沿用旧 v1 合流的 SPEC-0577 等值切片 |
| 所属 Phase | 4 |
| 路线图 | [L1](../../roadmap/by-stage.md#p3-语言增量) |
| 前置 Spec | [SPEC-0361](../../archive/specs/0361-refine-generic-value-class.md) |
| 语言规范 | [Guide 03 的值语义能力](../../guide/03-types-generics.md#值语义能力) |

## 交付范围

同型 Copyable value class 的两个操作数按源码顺序各求值一次，先保留左值，再求右值。
Refine 按已验证的声明顺序投影字段，遇首个不等字段即结束；`!=` 反转该次完整比较。
嵌套值类、可空字段的 presence、浮点比较和 Range 序列等值沿用各自规则。结构哈希、枚举结构等值及 MoveOnly 字段比较继续由 L1 其他切片跟踪。

## 验收

- 旧 SPEC-0577 的原始 `p35_value_eq` 在历史主干两入口首报 `UnsupportedNode`。
  旧切片在 macOS 验过原始探针、字段短路、右侧重绑、嵌套／可空字段、浮点边界和 Range 等值，并核对 SSA 投影顺序。
- 目前的 macOS arm64 与固定 Linux x86_64 各通过四项原生 CLI 回归。原始 `p35_value_eq`
  在两宿主的单文件、项目运行均精确输出 `veq\n`，语料已晋升并保留原始源码和历史基线。
  macOS 的 SSA 回归通过，核对字段按声明顺序投影。正式双宿主 CI 待验。

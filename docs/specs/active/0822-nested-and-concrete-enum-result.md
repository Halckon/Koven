# SPEC-0822：Result 的一层嵌套与具体泛型枚举

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：维护连续传播和具体枚举的成功值交付时 · **唯一真源**：本切片验收，语言语义以 Guide 为准

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 候选基点 | `27c0664eaf7e436ac965486c290bc7df9542a870` |
| 所属 Phase | Phase 2，复用既有 Phase 3 与 4 |
| 路线图 | [N08](../../roadmap/by-stage.md#p2-补齐现有-guide-能力) |
| 前置 Spec | [SPEC-0595](0595-result-propagation-native.md)、[SPEC-0617](0617-result-propagation-payloads.md)、[SPEC-0756](0756-copyable-enum-result-success.md) |
| 语言规范 | [Guide 09 Result 传播](../../guide/09-nullability-errors.md#resultt-e-与-postfix-) |

## 合同

可信标准 `Result` 的成功载荷可以是一层内建 `Result`，其两个载荷均为既有内建标量、`Unit`
或 `String`。连续、分组或分开绑定的两个 `?` 各使用自己的载体、活动标签以及 Err 交付规则。
若任一层为 Err，沿该处既有 ControlTransfer 提前退出，释放相应作用域的局部值。

成功载荷也可以是完全实例化的 Copyable 泛型枚举，变体字段模板须是该枚举的直接类型参数或闭合
类型。Phase 2 保留具体枚举的类型身份。Phase 4 沿既有 tagged 布局读取 Copyable 载体，
或从拥有型载体的活动 Ok 交付相同具体枚举。泛型体中尚未实例化的枚举、嵌套模板与 MoveOnly
泛型成功枚举继续由现有准入处理。

## 验收

- 当前固定 Linux 基线在连续、分组、分开绑定、Copyable 嵌套及具体泛型枚举传播上报告 L0165。
  两入口普通构造对照均通过。
- 固定 Linux 合流通过两项普通原生双入口回归。连续、分组及依次绑定共用采用原输入的输出，
  Err 保留内层或外层错误，各路径按原顺序恰好清理一次 Guard。具体泛型枚举覆盖 Int/Long
  实例、闭合 Long 字段、空变体、可复制载体复用及拥有型错误返回。
- 独立复审核对出普通泛型枚举路径会误接纳内层可空或三层标准 Result。按内建声明身份隔开后，
  两入口各拒绝这两个形状。内外错误类型不符仍报 L0084，借用 MoveOnly 载体仍报 L0133，
  未实例化的泛型成功载体仍报 L0165。正式双宿主 CI 待验。

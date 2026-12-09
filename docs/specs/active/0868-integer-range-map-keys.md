# SPEC-0868：整数 Range 的 Map 键

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：排查 IntRange/LongRange 键的等值与哈希 · **唯一真源**：本片验收，语言语义以 Guide 为准

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | Phase 2、4 |
| 基点 | 冻结合流树 `6200db81a1aeb6af9f8046fc241e5701294833d6`（未提交的本地候选树，无法直接检出；本账本随交付提交 [`45168d116c`](https://github.com/Halckon/Koven/commit/45168d116c946173f0298fb7a85c1c28bec4a5f2) 入库） |
| 路线图 | [L1](../../roadmap/by-stage.md#p3-语言增量) |
| 前置 Spec | [SPEC-0863](0863-integer-map-keys.md)、[SPEC-0865](0865-structural-map-keys.md) |
| 语言规范 | [Guide 03 值语义能力](../../guide/03-types-generics.md#值语义能力)、[Guide 04 整数 Range](../../guide/04-expressions-operators.md#整数-range-与显式整数转换) |

## 范围

以 `IntRange` 和 `LongRange` 的内建身份通过现有 Hashable 检查。Map 复用已登记的 Range
布局和普通 Range 的升序序列等值比较。哈希使用归一化首尾与空标记，同型空区间共用一个
哈希值。值类中的 Range 字段沿现有结构键规则递归处理，覆写、删除和扩容沿用已有 Map 实现。

## 验收

- 历史基线 `fc8d251e2096033721d9f46564a70891ccbe99ffdf20dc3e02738852d7a92dd3`
  在单文件、项目入口各报告四条键能力诊断 L0161。
- 历史 macOS 候选 `037bf6fdbb641dda316e71096291ae0f1a31eb66b64beaba733df88b01a103a7`
  的两入口定向原生回归覆盖开闭区间等价、空范围、不同单点、覆写与删除、Long 极值、
  高位不同的 48 键扩容、只读查询，以及含 Range 结构键删后重插的全部 51 个迭代位置。
  普通 Range 等值对照也在两入口通过。
- 当前合流在固定 Linux x86_64 通过两项双入口原生回归，覆盖两种 Range 键、含 Range 的结构键、
  覆写删除、扩容与迭代顺序。已有整数 Range 构造、比较和存储对照也通过。正式双宿主 CI 待验。
  原始 [v22_range_with_map](../../../conformance/probes/v22_range_with_map.ko) 使用 Int 键。

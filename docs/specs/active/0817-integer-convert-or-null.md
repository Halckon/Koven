# SPEC-0817：八种整数的不终止转换

> **性质**：实施合同与验收账本 · **状态**：in-progress · **读取时机**：维护整数 `toXxxOrNull()` 时 · **唯一真源**：本片范围和验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 基点 | `e6a3434229eec67324360694acf44fbd56906c6a` 上的联合树 `4d25a478081b9ad38536978c86a6f5343a6be38b`（未提交的本地候选树，无法直接检出；本账本随交付提交 [`86839206bf`](https://github.com/Halckon/Koven/commit/86839206bf6b16629a5d39d119d3bffa966ee109) 入库） |
| 所属 Phase | 2、4 |
| 路线图 | [L3b 与 L20](../../roadmap/by-stage.md#p3-语言增量) |
| 前置 Spec | [SPEC-0327](../../archive/specs/0327-checked-integer-conversions.md)、[SPEC-0815](0815-inline-nullable-integer-equality.md) |
| 语言规范 | [Guide 04 整数转换](../../guide/04-expressions-operators.md#整数-range-与显式整数转换) |

## 实施范围

迁移历史整数切片的八种 builtin receiver 和 64 个 `toXxxOrNull()` 成员。Phase 2 发布调用、
接收者和可空目标类型的确定身份。同名源码方法沿普通调用分派。Phase 4 读取一次接收者，用
原有 `CheckedIntegerConvert` 计算目标整数和失败标志。成功边包装目标值，失败边交付同型
`null`，两边复用既有可空布局合流。`toXxx()` 仍在越界边执行既有 Abort。

该切片限八种整数与现有可空表示。浮点转换和 Char 码点的签名与行为仍待后继 Guide。

## 验收

- 旧工作树的这项实现使用编号 0572。现行编号已由
  [F6 workspace manifest Spec](../../archive/specs/0572-f6-lsp-workspace-manifest-machine-proof.md)占用。
  历史基线的原公开两入口均拒绝 `Int.toByteOrNull`，诊断为 L0080。
- 历史实现通过 7 项 Phase 2 回归与 2 项双入口原生回归，覆盖全部 64 对、一次接收者求值、
  负数转无符号、ULong 上半域、零值 presence 及同一 Unit 的 Map 查询。
- 另有同一历史编译器的两入口端点实跑，每入口 228 项，其中 128 项得到精确目标值，
  100 项得到 `null`。独立端点 oracle 的回执 SHA-256 为
  `d8b66ad9a44e4f464988f7afafe30b7b445f987a1814d44d0625855c36d02ae3`。
- 固定 Linux 的候选迁移通过 7 项前端与 4 项原生定向回归。在主干 `7b6ce9f7` 的
  CLI 合流候选上，64 组合、一次接收者求值和边界回归再次通过单文件与项目入口。
  正式双宿主 CI 待验。

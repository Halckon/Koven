# SPEC-0749：直接读取 Result 传播后的值类字段

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：维护分组后缀传播表达式的字段读取 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 当前基点 | v1 候选树 `5f880038ac0b04860d9d921d95f7b40519657763`（未提交的本地候选树，无法直接检出；本账本随交付提交 [`86839206bf`](https://github.com/Halckon/Koven/commit/86839206bf6b16629a5d39d119d3bffa966ee109) 入库） |
| 所属 Phase | 4，消费既有传播与字段事实 |
| 路线图 | [N08](../../roadmap/by-stage.md#p2-补齐现有-guide-能力) |
| 前置 Spec | [SPEC-0740](0740-copyable-value-class-result-success.md)、[SPEC-0742](0742-inline-nullable-value-class-result-field.md) |
| 语言规范 | [Guide 09](../../guide/09-nullability-errors.md)、[Guide 11](../../guide/11-copyability-layout-construction.md) |

## 交付

分组后的 `(incoming?).field` 接受既有 Result 传播描述符交付的 Copyable 值类，字段身份来自现有投影描述符。
只求值一次传播接收者，活动 Ok 边沿声明索引复制字段。若原操作数终止，或 Err 形成提前返回，该路径不读取字段。
内联可空标量字段沿用 SPEC-0742 的布局与完整存在位。

## 验收

- 当前固定 Linux 基线中，普通 Long 最小输入和原始 Long? 组合两入口通过 check，原生均报 UnsupportedNode。
  使用具名中间值的普通 Long 对照仍通过。
- 原生回归核对普通 Long 字段值、单次求值、原错误和每条退出路径清理。SSA 回归核对字段索引 1 只出现在 Ok 后继。
- 固定 Linux 定向原生通过。普通 Long 和内联 Long? 原样对照在两入口都匹配历史输出，具名中间值对照继续通过。定向 SSA 验证唯一投影位于 Ok 后继且使用声明索引，正式双宿主 CI 待验。

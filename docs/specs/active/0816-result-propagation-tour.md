# SPEC-0816：Result 的异成功类型传播教程

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：维护公开教程中的 Result 传播示例 · **唯一真源**：示例边界与验收记录

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 6 |
| 路线图 | V5 |
| 基点 | `4d25a478081b9ad38536978c86a6f5343a6be38b` 的 v1 候选树 |
| 前置 Spec | [Result 传播](0595-result-propagation-native.md)、[文本 API](0731-public-text-segmentation.md) |
| 示例 | [parse-duration](../../tutorials/koven-tour.md#parse-duration) |

## 交付

教程用 `parseLong` 的 `Result<Long, ParseError>` 展示同错误类型下的 `?` 传播。
成功值在调用函数内用于生成 `String`，失败分支由调用方匹配原 `ParseError` 的字节偏移。
具名 Markdown fence 是唯一源码，教程清单核对 build、直接运行产物、run 的完整输出。

## 验收

- 复用早期 Guide v0.49 候选已验收的原源码 SHA-256
  `6f7f27a6610fdd2d7748af104930667f4dea0be56e7bb56d4ca29d1d3c7144be`。
  既有单文件与项目验收的 stdout 均为 `125 ms` 和 `invalid digit at byte 2` 两行。
- 当前候选复用固定 Linux x86_64 编译器，单文件与项目各通过三条普通命令。
  回执 SHA-256 为 `0afba801fd248359e85036f600822f2db824e6fcfc88db41cb00199346791993`。
  正式双宿主 CI 待验。

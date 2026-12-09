# SPEC-0727：Result 后缀传播的顺序容器成功值

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：核对顺序容器的 Result 成功载荷 · **唯一真源**：本片范围及验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 当前基点 | v1 候选树 `2543eaf9eb93b78a61710312980f6c7326643570`（未提交的本地候选树，无法直接检出；本账本随交付提交 [`86839206bf`](https://github.com/Halckon/Koven/commit/86839206bf6b16629a5d39d119d3bffa966ee109) 入库） |
| 历史基点 | `7e4a3d45bd68c550a1a814d34cdf0e6517342849` 的 v1 合流候选 |
| 所属 Phase | 2，沿用 Phase 3 和 Phase 4 的传播路径 |
| 路线图 | [N08](../../roadmap/by-stage.md#p2-补齐现有-guide-能力) |
| 前置 Spec | [SPEC-0862](0862-result-propagation-native.md)、[SPEC-0867](0867-result-propagation-payloads.md) |
| 语言规范 | [Guide 09](../../guide/09-nullability-errors.md#resultt-e-与-postfix-) |

## 交付

成功载荷是具有闭合具体元素类型的内建 `Array`、`List` 或 `MutableList` 时，Phase 2 发布既有的后缀传播描述符。
容器从内建类型身份识别，元素类型沿现有类型图递归确认。Phase 4 沿活动 Ok 交付原容器所有者，并核对容器及元素布局。
Err 使用相同错误类型，沿原载体或异载体传播及既有提前退出清理。

(L6) 的有界文件读取需要可传播带字节数组的成功值。公开 I/O 类型、运行时和原 `config_parse` 的活动字段迭代
仍依各自合同验收。

## 验收

- 历史 0724 的 macOS 与 Linux 基线在顺序容器成功载荷处报 L0165。历史修订的双入口运行覆盖
  Array、List、MutableList 的值、活动 Ok 载荷所有权、异载体原错误和退出清理。每宿主的 24 条双入口回执
  SHA-256 分别为 `25c73b9e3e5cb50982357b63da02896c0f289aba74ce11720d99f08d62e49768` 和
  `265fba702e0b431832e27c7c6addcd7ef6237f61830e3d060aca09eac138c63b`。
- 历史配置派生输入保留原 `Cursor`、`parseConfig` 及三段输入。使用 `?` 读取配置列表长度时，
  两入口输出 `4 settings` 和两条原错误。源码 SHA-256 为
  `bc0845d16220fc5961860c13328ed6637e8eb7f58f80b862061308b0496f0189`。
- 当前固定 Linux 的 Array、List、MutableList 定向原生及 CLI 拒例通过。三个原样输入
  `array-list`、`mutable-carriers`、`config-consumer` 在两入口由 L0165 转为匹配预期 stdout。
  开放 `List<T>` 保持 L0165，异错误类型保持 L0084，被借用载体报告 L0133。正式双宿主 CI 待验。
- 以文本导出的字节副本和通用构造提供 `Array<UByte>`，两个入口都输出 `2\nbytes error\n`。
  通用构造输入同时核对两个字节值。对借用的 MoveOnly Result 判别仍有既有原生边界，
  对照将报告函数改为判别局部自有载体后通过。

# SPEC-0741：标准库 Result 丢弃诊断教程

> **性质**：交付及验收账本 · **状态**：in-progress · **读取时机**：维护公开 Result 诊断教程时 · **唯一真源**：本片教程验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 6 |
| 路线图 | [V5](../../roadmap/by-stage.md#p5-验收与发布) |
| 前置 Spec | [SPEC-0570](../../archive/specs/0570-result-must-use.md)、[SPEC-0731](0731-public-text-segmentation.md) |
| 语言规范 | [Guide 09](../../guide/09-nullability-errors.md#result-必须被使用) |

## 交付范围

教程展示在语句位置丢弃 `parseLong` 结果时报 `L0171`。定向构建比较完整结构化诊断，
包括范围和三种处理提示。项目入口的对照保留相同调用，只加包头及调整相应源码位置。

## 验收

- 原教程示例源码 SHA-256 为 `ba79631fa3a18ee2edf207d526222f4c502db93d9f5b31323afc0b1a67cf5eb5`。
- 复用联合候选 tree `0f52a94398a6399cf455166ad5b6441948d51da7`（未提交的本地候选树，无法直接检出；本账本随交付提交 [`86839206bf`](https://github.com/Halckon/Koven/commit/86839206bf6b16629a5d39d119d3bffa966ee109) 入库） 对应的 macOS arm64 和
  Linux x86_64 编译器。两个宿主、两种入口共四次失败构建均返回 1，stdout 为空，stderr 的规范 JSON
  与合同一致，无多余编译产物。覆盖 35 组教程执行合同中的新增一组。
- 正式双宿主 CI 待验。

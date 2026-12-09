# SPEC-0682：借用容器字段的 Copyable getOrNull

> **性质**：交付合同及验收账本 · **状态**：in-progress · **读取时机**：维护容器字段接收者的非终止读取 · **唯一真源**：本切片的交付范围和验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4 |
| 基点 | 联合树 `ea6ae697257d89b9aaa2e03a592c1ece47a8442c`（未提交的本地候选树，无法直接检出；本账本随交付提交 [`86839206bf`](https://github.com/Halckon/Koven/commit/86839206bf6b16629a5d39d119d3bffa966ee109) 入库） |
| 路线图 | [L20](../../roadmap/by-stage.md#p3-语言增量) |
| 前置 Spec | [SPEC-0873](0873-copyable-container-get-or-null.md) |
| 语言规范 | [Guide 12](../../guide/12-collections-destructuring.md#索引是-place不是隐式-owned-返回) |

## 交付范围

用同一次 `getOrNull` 调用发布的共享接收者事实核对字段身份。已有的稳定类字段和具名
Result 活跃载荷沿共享字段投影借用，并在下标求值前形成 loan。有效下标复制元素，
越界返回 null，已有可空元素仍直接交付单层可空值。临时 owner 字段保留已有前端准入。

下标含 `?` 时，与 N08 的 SPEC-0876 顺序合验。成功边保留接收者 loan 完成查找，
失败边沿已有控制转移事实结束此次借用并清理 owner，转移原错误值。

## 验收

- 历史基线在两个公开入口均通过前端。稳定字段的原生首错为 `MissingFact`，活跃载荷为
  `UnsupportedNode`。对照回执 SHA-256 为
  `4170897e14261c1d55e7cc1a76619fb46066282b0433bec54cc1f3d3160b1d66`。
- 历史 macOS arm64 和 Linux x86_64 的原生用例通过两入口，覆盖稳定 Array 字段、
  活跃 Ok Array 和 Err List、具体值类与可空元素、上下界、`Err(31)` 保留和一次析构。
  macOS 回执 SHA-256 为 `dd298ca01d8648294e27381700e8c0d1f24fea7a3a9ff0dfcb61e6eb320cbc93`，
  Linux 合流回执 SHA-256 为 `80b50e3be97f2a59bf0a4663b3dc51af7680b27394602a989c59668e838d7280`。
- 历史定向 SSA/LLVM 验证稳定字段共享借用、边界检查，以及只在命中控制流读元素。
  当前固定 Linux 在合入 SPEC-0876 后，两入口原生场景与上述 SSA/LLVM 定向均通过。
  正式双宿主 CI 待验。

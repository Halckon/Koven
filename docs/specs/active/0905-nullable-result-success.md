# SPEC-0905：Result 可空标量成功值的传播

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：核对 N08 内联可空标量成功载荷的支持范围 · **唯一真源**：本片交付及验收记录

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2，贯通既有 Phase 3 与 Phase 4 |
| 基点 | v1 候选树 `312e70f0f913411436398a7e7a0d971c53778156`（未提交的本地候选树，无法直接检出；本账本随交付提交 [`489d7119ce`](https://github.com/Halckon/Koven/commit/489d7119ce9ddd0a0494d309e51f6e86ddfd92b2) 入库） |
| 路线图 | [N08](../../roadmap/by-stage.md#p2-补齐现有-guide-能力) |
| 前置 Spec | [SPEC-0862](0862-result-propagation-native.md)、[SPEC-0867](0867-result-propagation-payloads.md) |
| 语言规范 | [Guide 09](../../guide/09-nullability-errors.md#resultt-e-与-postfix-) |

## 交付

内建 Result 的成功载荷为可空整数、Boolean、Char、Float 或 Double 时，Phase 2 发布既有的后缀传播
描述符。Copyable 载体读取活动 Ok 字段，拥有型载体从活动 Ok 拆解后复制字段。两种路径都交付完整的
内联可空值，保留存在状态与标量位。同载体 Err 交付原载体，异载体 Err 交付原错误值，两者沿用普通
return 的资源清理。此前 [SPEC-0756](0756-copyable-enum-result-success.md) 的枚举准入继续适用。

## 验收

- 较早 v1 候选在无 postfix 的对照中，通过单文件与项目入口构造并识别了 Int、Boolean、Char 和
  Double 的 `Ok(null)`。加入 postfix 后两入口报 L0165。原回执 SHA-256 为
  `7193582e9fa105a3732065d980614618a1c9e269a61c5144c7cd16e37df14c7c`。
- 较早补丁的 macOS arm64 原生回归通过两入口，覆盖单次求值、`Ok(null)`、`Ok(0)`、Boolean false、
  Char「文」、Double、两种 Err 载体与一次清理。补充对照覆盖其他七种整数位宽及 Float，原回执
  SHA-256 为 `d8838c1d5120444bb02fbfd12ce7e7f0ed48eadb6a0670e6673c5dfe50303fd9`。
- 本候选延用两项原生回归及 SSA/LLVM 结构测试，并在已有前端诊断矩阵加入可空成功值的异错误类型
  回归。定向 Rust、双入口原生与正式双宿主 CI 待验。
- 较早候选可构造和销毁含 `String?` 的 Result，观察活动字段仍在 Phase 4 失败。`Unit?` 的构造
  对照也在 Phase 4 失败。两项均在没有 postfix 的情况下复现，原回执 SHA-256 分别为
  `5ebdf39540cca8e172eb478bff4b1777e836a0be9f7f31e1983ecf398c43c228` 与
  `095570c6bd0ef19cd35195cb9ae49d3675e178bf03579c81a04c6816ad87f396`。

## 当前候选验证

固定 Linux 当前候选通过两项原生回归。Copyable 内联枚举的新增准入仅识别可信 Result 的活动
Ok 标量字段，Error 类型与 Ok 同为 Int? 的构造对照两入口仍在原生阶段拒绝。
SSA／LLVM 定向同样核对活动 Ok 边读取完整可空值，以及同型可空 Err 的布局拒绝。

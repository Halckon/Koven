# SPEC-0876：顺序容器 getOrNull 下标中的 Result 传播

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：维护下标求值期间的 Result 提前返回 · **唯一真源**：本切片的范围与验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4 |
| 移植基点 | 候选树 `ea6ae697257d89b9aaa2e03a592c1ece47a8442c`（未提交的本地候选树，无法直接检出；本账本随交付提交 [`45168d116c`](https://github.com/Halckon/Koven/commit/45168d116c946173f0298fb7a85c1c28bec4a5f2) 入库） |
| 路线图 | N08、L20 |
| 前置 Spec | [SPEC-0867](0867-result-propagation-payloads.md)、[SPEC-0873](0873-copyable-container-get-or-null.md) |
| 语言规范 | [Guide 09](../../guide/09-nullability-errors.md#resultt-e-与-postfix-)及[Guide 12](../../guide/12-collections-destructuring.md) |

## 交付范围

`getOrNull(index()?)` 按已发布的接收者和下标描述符建立临时共享借用。
Ok 边保留借用到下标检查与读取结束。Err 边按现有 Result 传播合同保留原错误值，
逆序结束本次查找创建的接收者借用，再消费该控制转移点的析构事实。
临时值仅在实际接收者 owner 槽与已发布的转移析构逐一对应时放行。
透明括号共用同一 owner 槽，正常清理后同时退休相应别名。
新增路线限于当前可证明的具名、临时与 [SPEC-0682](0682-projected-copyable-get-or-null.md) 所列字段接收者。
顺序容器的其他索引操作即使未新建接收者借用也保留原准入，混合帧不会扩大放行。
循环 provider 和其他调用暂存继续遵守各自原有准入。

## 验收

- 历史 SPEC-0873 候选对原始双入口 check 成功，原生返回 `UnsupportedNode`。
  历史 macOS 的三项原生回归覆盖具名和临时接收者、同载体与跨载体的原错误、Unit 容器，
  以及分组临时值连续调用。
- 当前固定 Linux 在同一份旧源码上复现单文件与项目的原生首败。
  联合候选的 7 项 `container_get_or_null::` 测试通过，涵盖上述三项及字段接收者。
  原样复核的嵌套 getOrNull 在两个入口保留正常值和 Err(73)。混合普通下标读取或赋值
  仍在原生阶段拒绝，普通下标交换与赋值的对照仍通过。
- 固定 Linux 定向 SSA 与 LLVM 验证通过。Err 直接返回原载体，共享借用先于接收者 owner 析构结束，
  成功和失败两边均只析构一次。正式双宿主 CI 待验。
  原始验收语料不含这条 getOrNull 下标传播路径。

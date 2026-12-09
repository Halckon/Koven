# SPEC-0689：Box 拆箱调用的前端所有权交接

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：维护内建 Box 拆箱调用与消费事实 · **唯一真源**：本片范围和验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 基点 | `ccee705cd4487a16032a23cc0b15f27ca74f362c` 上的联合树 `32464cfbe84cb86f7d94c2c81052068a7aa88aa0`（未提交的本地候选树，无法直接检出；本账本随交付提交 [`86839206bf`](https://github.com/Halckon/Koven/commit/86839206bf6b16629a5d39d119d3bffa966ee109) 入库） |
| 所属 Phase | 2、3 |
| 路线图 | [N07、L8](../../roadmap/by-area.md) |
| 前置 Spec | [SPEC-0681](0681-box-value-place.md) |
| 语言规范 | [Guide 11](../../guide/11-copyability-layout-construction.md#内建-box-身份与实参边界) |

## 交付范围

普通 `box.unbox()` 使用可信内建 Box 的 receiver 和零个实参、类型实参。类型检查记录带源码
身份的调用与 receiver，结果为实际载荷类型。现有 Value 接收者合同交付具名或临时 Box，
调用方不再清理已经消费的外壳，得到的载荷沿自己的析构路径处理。普通同名方法仍按原签名解析。

旧候选的两项定向验证最终类型准入、具名和临时消费、载荷析构及借入、已消费和有活跃借用的
拒绝。旧 macOS 两入口 12 条公开命令还核对了错误实参、同名普通类和原生接线点。
当前本地候选在 macOS arm64 与固定 Linux x86_64 各通过两项所有权回归。原生验收见
[SPEC-0701](0701-box-unbox-ssa.md)。

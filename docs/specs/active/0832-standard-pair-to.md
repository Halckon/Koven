# SPEC-0832：标准 Pair 与中缀构造

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：实施或验证标准 Pair 及中缀 to 时 · **唯一真源**：本次实施，语言合同以 Guide 为准

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2、3、4、5 |
| 路线图 | [S6](../../roadmap/by-stage.md#p3-语言增量) |
| 语言规范 | [Guide 02](../../guide/02-names-files-packages.md#标准-pair)、[Guide 04](../../guide/04-expressions-operators.md#标准-pair-构造运算符) |

## 实施

`crates/lang-std/koven/core/pair.ko` 由两种公共 driver 入口追加为可信标准源。名称环境
接入名义 Pair。现有中缀节点按固定标准构造器进入值类实参推导和构造描述符。
Phase 3 按可信身份校验两项原操作数并沿原构造交付与清理流程运行。Phase 4 复用普通
泛型值类构造。带初值 `mapOf` 继续沿独立合同推进。

## 验收

- 固定 Linux 和历史 macOS 基线中，原样 s02/s03 双入口分别首报 L0080、L0165。
  相同源码、项目变换及输出目标在 macOS 和固定 Linux 的合流候选中全部通过。
- 原生对照核对标准身份、遮蔽、期望类型、单次左后右求值，以及右侧有条件提前退出时
  普通 String owner 的使用。Phase 3 同一 pending temporary 清理测试对比中缀与显式构造。
- 双入口的右侧无条件 `return` 对照可通过前端，原生仍在既有值类构造交接报 MissingFact。
  两种源码写法一致，正式 CI 与此通用构造边界待验。

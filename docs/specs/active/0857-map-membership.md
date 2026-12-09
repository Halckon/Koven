# SPEC-0857：Map 中缀包含性检查

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：实现或核对 Map 中缀查询时 · **唯一真源**：本片交付及验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 基点 | `9ffb63d766cabfa755d38098b565d8d33eedc2f5`，联合候选 tree `8fc0c7215d7f1b0a074c99f99e737d54b92bb68a`（未提交的本地候选树，无法直接检出；本账本随交付提交 [`45168d116c`](https://github.com/Halckon/Koven/commit/45168d116c946173f0298fb7a85c1c28bec4a5f2) 入库） |
| 所属 Phase | Phase 2、3、4 |
| 路线图 | [L1](../../roadmap/by-stage.md#p3-语言增量)、[V1](../../roadmap/by-stage.md#p5-验收与发布) |
| 语言规范 | [Guide 04](../../guide/04-expressions-operators.md)、[Guide 12](../../guide/12-collections-destructuring.md) |

## 交付范围

Guide v0.48 启用既有语法的 Map `in` 与 `!in`。键先求值，随后求值容器，两者各求值一次。
`!in` 对同次查找的 Boolean 结果取反。方法形式 `.contains(key)` 先求值接收者。

Phase 2 检查键类型并复用现有查询描述符。Phase 3 保持具名键的共享借用至查询或提前退出。
Phase 4 复用 Map 包含查询和清理。键侧提前返回时跳过容器求值，容器侧提前返回时清理已构造的键临时值。

## 验收

- macOS arm64 通过 4 项公开编译器集成测试，覆盖中缀与方法的求值顺序、提前退出、键型及活跃借用诊断，
  以及原始 `word_count` 的单文件和项目构建与执行。
- 原生清理测试检查正常和提前退出路径上临时键的分配与释放顺序，macOS arm64 通过 1 项。
- 原始 `word_count` 的公开 `check` 与 `run` 双入口均返回 0，两个入口的运行 stdout 各为
  187 字节，与原始 oracle 逐字节一致，SHA-256 为
  `3b1a26f04983fb6bb189548492f1e9e766ed3de2b03f2a658e4f7a3f1c780adc`。
- 固定 Linux 在迁移前的联合候选双入口复现 L0165。迁移后 4 项 CLI 回归通过，原样程序两入口
  与 macOS 的运行输出及原始 oracle 逐字节一致。
- 固定 Linux 对候选树 `0f52a94398a6399cf455166ad5b6441948d51da7`（未提交的本地候选树，无法直接检出；本账本随交付提交 [`45168d116c`](https://github.com/Halckon/Koven/commit/45168d116c946173f0298fb7a85c1c28bec4a5f2) 入库） 的原程序两个入口做 ASan
  与独立 LSan，四次均返回 0、匹配 stdout 且 stderr 为空。检测器的干净与触发对照均符合预期。
  正式 Actions 同次证据待验。

## 与 #688 的对应

[#688](https://github.com/Halckon/Koven/pull/688) 是同一 Spec 的独立主干候选（自交接分支 `feature/spec-0609`
`8a927d10`（仅存于本地交接，见[交接文档](https://github.com/Halckon/Koven/blob/b03b81cc15ea/docs/development/v1-handoff-2026-12-04.md)）重放，头
[`8c481b07cd`](https://github.com/Halckon/Koven/commit/8c481b07cd388d456f6b16d439ebdcf2566b0ee4)），合同正文与本页一致：键先求值、再求值 Map，各一次；
`!in` 取反同次查询；`.contains(key)` 先求值接收者。其独立验收记录原始 `word_count` 源码 SHA-256
`e0acd2673ee5ce051246067fb593f7fd4bb6da759aa60ccd0e031629149fb5de`，输出 SHA-256 与上文 oracle 相同。
本页实现已随 v1 集成合流进入 #693；#693 合入主干后 #688 的代码重叠，应关闭并以本页为唯一账本。

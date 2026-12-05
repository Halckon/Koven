# SPEC-0858：L21 的 Unit 结果载荷

> **性质**：实施合同与验收账本 · **状态**：in-progress · **读取时机**：核对进程入口前置的零大小结果载荷时 · **唯一真源**：本片的边界与验证

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 迁移基点 | `9ffb63d766cabfa755d38098b565d8d33eedc2f5` |
| 所属 Phase | 4 |
| 路线图 | [L21](../../roadmap/by-stage.md#p4-文本与-io) |
| 前置 Spec | [SPEC-0349](../../archive/specs/0349-builtin-result-and-check.md) |
| 语言规范 | [Guide 11](../../guide/11-copyability-layout-construction.md#有限内联布局图) |

## 实现范围

已验证 enum case 的 Unit 实参只求值一次，正常继续边使用既有 Unit 表示形成 tagged payload。核验属性、
字段索引及实际活动 case 后，Unit 字段读取产生唯一 Unit 值。LLVM 仅给真正被 tagged union 引用的 case
聚合提供既有零大小字段表示，保留字段编号及普通字段对齐。普通聚合、共享控制块与 callable 的既有
Unit ABI 约束继续由原表和 verifier 执行。

## 验收

- 迁移前从与 `9ffb63d7` 同 crate 源码、锁文件与工具链的 macOS 基线运行对照。普通 Unit main 中
  `Result<Unit, String>` 的两入口均通过 `check`，原生构建均收到 `UnsupportedNode`。
  相同结构的 `Result<Int, String>` 和普通 Unit main 两入口均可构建。
- 初版 macOS 历史证据覆盖 `Result<Unit, Int>` 和 `Result<Unit, String>` 的两入口运行、Unit 表达式
  单次求值、活动字段读取以及动态字符串错误对照。迁移增加 tagged case 的字段编号及目标布局回归，
  并保留普通聚合和共享载荷的拒绝测试。
- 同主干与 SPEC-0731 的 macOS 组合定向运行
  `builtin_result_unit_payload_composes_with_scalar_and_owned_errors`，1 项通过。日志 SHA-256 为
  `30d31b125f3eed73b957bbc9852c1ae1bc2b1d6029d82fa871bb7e3ffbb32953`。
- 同一组合的 LLVM 单测 `tagged_unit_storage_preserves_field_indices_and_layout` 1 项通过，
  验证 tagged case 的字段索引、零大小与真实目标布局。日志 SHA-256 为
  `1b61cfb94a25ddfa80d2421147e8bcf966d7002b4a70534d80c569c2a83a9444`。
- 正式双宿主 CI 待验。

# SPEC-1500：V1 LevelDB 批次日志写入与恢复

> **性质**：实施合同 · **状态**：done · **读取时机**：核对 LevelDB 互操作时 · **唯一真源**：本批范围和验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | KOV-P6-1500 |
| 所属 Phase | 6，真实程序回放 |
| 语言规范 | [Guide v0.103](../../guide/README.md)，无合同变化 |
| 批准依据 | 用户要求持续复写，优先验证行为并定位绕路与能力缺口 |
| 前置 Spec | [SPEC-1499](1499-v1-ledger-positions.md) |

## 范围

复用 f08d67514 的独立导出和上轮日志写入候选。固定 LevelDB 29465588 与其 GoogleTest 子模块，
对比日志字节、原版数据库重开和 Koven 静态日志恢复。保留 dump 既有行为。
不改编译器、语言合同和冻结语料，不计时。只在独占临时目录中写新文件，不接管现有数据库。

## 验收

- [x] 运行原版 LogTest 与 WriteBatchTest，核对现有日志、表和清单输出。
- [x] 核对完整写入、跨块、部分写入、校验失败、覆盖、删除和多日志恢复。
- [x] 核对原生 Linux 定向回执。

## macOS ARM64 定向实测

从 1acda016f 导出并用 stage.py 固定新增补丁。使用 main 5fb316e3d 的发布构建，
按 [LevelDB 回放入口](https://github.com/Halckon/Koven/blob/82d77fc2b5f0a68ffd754a3b552c511962a16aa3/bench/v1-repairs/README.md#leveldb-批次日志互操作) 执行。

- 原版 C++ 的 LogTest 与 WriteBatchTest 共 43 项通过，单独验证参照实现。
  Koven dump 对照 25 项一致，含三个原生清单，另有八项只读输出检查。
- 25 组双向互操作核对 WAL 字节、原版 dump、Koven 恢复和原版两次重开。
  对照独立组帧 14 项，拒绝 10 个非法脚本与六个输出目标。原版另验双日志重开、
  续写序列和私有目录保护。
- 核对 99 个截断点、四个校验错误、六种文件顺序、六个格式错误及两种旧写入器重启。
  独立复核复现末块非法长度被静默忽略、较新值遮蔽旧冲突。修正后两个不可能的长度
  和六种冲突顺序均拒绝且无部分输出，重复相同操作仍可重放。
- 编译器缺口在单文件和项目均复现。字段 this.latest.requireValue 的借用通过 check，
  build 报 UnsupportedNode。改用自由函数借用 map 后两端输出 ok。尚未定位具体内部原因。
  既有 Book 24 与 Ledger 八条探针均保持原分类。
- 标准库缺少排他创建，先枚举目录再检查目标仍有竞态。只使用独占临时目录。
  全量缓冲、十六进制编码和按序列号留存操作属于复写实现成本，不归因于编译器。
  范围限于同库静态日志，未复写在线存储引擎。未测性能或执行全仓测试。

## 原生 Linux x86_64

[Actions 52308352034](https://github.com/Halckon/Koven/actions/runs/52308352034) 用 ce56576b2 验证 08e5c2507。
已核对三份提交身份和 [回执 18053844463](https://github.com/Halckon/Koven/actions/runs/52308352034/artifacts/18053844463) 的 SHA-256
`aff46ada96c4ff5d67decaa8872de6bf7d76c7d2d87dcc0e316d387ece92a9c9`。

已核对 287 份 Koven 源码、92 份驱动、编译器身份、上游版本和二进制清单。
两端 43 个原版测试名称、76 项既有证据摘要、14 组组帧、25 组互操作和
恢复对照的逐项结果一致。字段 Map 的直接写法在两个入口都通过检查并在构建时报
UnsupportedNode，替代写法输出一致。以上只覆盖离线日志，不代表完整数据库兼容。

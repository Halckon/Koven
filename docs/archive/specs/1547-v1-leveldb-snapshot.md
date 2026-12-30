# SPEC-1547：V1 LevelDB 离线目录快照

> **性质**：实施合同 · **状态**：done · **读取时机**：核对目录读取、表文件和 WAL 的合并边界 · **唯一真源**：本批范围与验收记录

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | KOV-P6-1547 |
| 所属 Phase | 6，真实程序复写与定向回放 |
| 语言规范 | [Guide v0.103](../../guide/README.md)，无合同变化 |
| 批准依据 | 用户要求优先复写、定位绕路及缺口，复用原始测试，独立验证两端 |
| 前置 Spec | [SPEC-1546](1546-v1-slice-stats-graph.md) |

## 范围

在关闭后的独占测试副本上，按 CURRENT 和 MANIFEST 选取存活的表及需要重放的日志。
复用 1500 的 WriteBatch、校验和、内部键和离线恢复逻辑。用 LevelDB 29465588 的原生迭代器对照。
只读快照不申请数据库锁，不对正在写入的目录、定制比较器或在线事务作保证。
不修改编译器、标准库、Guide 或冻结语料。

## 验收

- [x] 核对完整目录中的值、删除、旧文件和坏记录。确认无意外修改和解码失败时无部分输出。
- [x] 核对先前日志与 dump 的定向回归。
- [x] 核实原生 Linux 回执。

## macOS ARM64

主干 `fcafd69b3` 的 Release 编译器，冻结语料 `1acda016f` 加独立补丁。
[定向入口](https://github.com/Halckon/Koven/blob/82d77fc2b5f0a68ffd754a3b552c511962a16aa3/bench/v1-repairs/README.md#leveldb-批次日志互操作)使用 LevelDB `29465588` 和固定的
GoogleTest `a35bc769`，原版关闭 Snappy 与 Zstd。C++ 仅用于生成输入和读取对照副本。

- [10 个原版数据库](https://github.com/Halckon/Koven/blob/82d77fc2b5f0a68ffd754a3b552c511962a16aa3/bench/v1-repairs/programs/level_db_checks.py)共 261 行、312834 字节。
  原有日志入口不支持目录。新增 `logfile.snapshot` 的输出与另一副本的原版迭代器逐字节匹配。
  检查文件内容、目录项和元数据，未见改写。覆盖空库、压实、多表、二进制、删除、旧文件及跨块长值。
- [清单和日志](https://github.com/Halckon/Koven/blob/82d77fc2b5f0a68ffd754a3b552c511962a16aa3/bench/v1-repairs/programs/level_directory.py)37 项中 24 项要求明确拒绝。
  [表文件](https://github.com/Halckon/Koven/blob/82d77fc2b5f0a68ffd754a3b552c511962a16aa3/bench/v1-repairs/programs/level_table_checks.py)164 项中 149 项要求拒绝且无部分输出。
  独立复核后补齐非规范日志别名、序号可见性、空批次、跨块内部键序、报告排他创建和链接拒绝。
- 原版 LogTest、WriteBatchTest、FileNameTest 和 VersionEditTest 合计 46 条通过。
  另验 dump 25 条与只读输出 8 条，批次互操作 25 组、99 个截断点、4 个校验错误，
  以及 6 个日志顺序、6 种非法批次、2 次旧写入器重启、2 个非法长度、6 个冲突顺序。
- [第 21 组](https://github.com/Halckon/Koven/blob/82d77fc2b5f0a68ffd754a3b552c511962a16aa3/bench/v1-repairs/compiler-gaps.md#第-21-组的最小复现)复现两级字段作实参时
  的构建拒绝。11 份源码的单文件与项目检查均通过，10 次直接构建失败，12 次对照运行成功。
  使用局部借用，无需复制存活文件集合。原有第 13 组的 4 条观测也保持原分类。

快照依赖稳定目录与默认比较器。没有接管原数据库、补写清单、执行后台压实或处理并发更新。
一次性读取和十六进制中间表示会增加内存占用，未测耗时或峰值内存。未运行全仓测试。

## 原生 Linux x86_64

[Actions 52492344311](https://github.com/Halckon/Koven/actions/runs/52492344311) 用 6c4c91ac1 验证 df8a2fd87。
已核对三份提交身份和 [回执 18131549551](https://github.com/Halckon/Koven/actions/runs/52492344311/artifacts/18131549551) 的 SHA-256
`f28034ea7015798fe12d4425a729248102333735c0a8854ec0fd7a156e1d5038`。
10 个目录共 261 行，另有 37 个清单和日志检查、164 个表相关检查。
上游 46 条 GoogleTest、25 组日志双向恢复、99 个截断前缀和 4 个校验失败向量均已核对。
第 21 组共 22 条编译器观测，10 次构建拒绝和 12 次运行结果与 macOS 逐项一致。

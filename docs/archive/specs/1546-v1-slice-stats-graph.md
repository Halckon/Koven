# SPEC-1546：V1 CSV 切片与统计、拓扑排序合并输出

> **性质**：实施合同 · **状态**：done · **读取时机**：核对切片错误位置、统计与拓扑排序输出 · **唯一真源**：本批范围与验收记录

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | KOV-P6-1546 |
| 所属 Phase | 6，真实程序复写与定向回放 |
| 语言规范 | [Guide v0.103](../../guide/README.md)，无合同变化 |
| 批准依据 | 用户要求优先复写、定位绕路及缺口，复用原始测试，独立验证两端 |
| 前置 Spec | [SPEC-1545](1545-v1-command-errors.md) |

## 范围

对照 xsv slice、stats 和 sbase tsort，核对实际输入、写出文件与错误到达的顺序。
复用冻结程序和上轮驱动。补充编译器问题中尚未核实的枚举字段括号例。
不修改编译器、标准库、Guide 或冻结语料。

## 验收

- [x] 对照各命令修正前后的进程状态与双流。
- [x] 核实原生 Linux 回执。

## macOS ARM64

固定主干 `fcafd69b3` 的 Release 编译器，sbase `52f075d1` 和 xsv `2b4cbaa0`。
使用[定向驱动](https://github.com/Halckon/Koven/blob/82d77fc2b5f0a68ffd754a3b552c511962a16aa3/bench/v1-repairs/README.md#切片统计和拓扑排序合并流)与独立目录。
[28 个目标核查表](https://github.com/Halckon/Koven/blob/82d77fc2b5f0a68ffd754a3b552c511962a16aa3/bench/v1-repairs/coverage.md)记录绕路代价和未覆盖的边界。

- [切片](https://github.com/Halckon/Koven/blob/82d77fc2b5f0a68ffd754a3b552c511962a16aa3/bench/v1-repairs/programs/slice_cases.py)由 57/280 到 280/280，
  其中非等宽记录 88 条。索引互读由 0/9 到 9/9。均比较状态、双流和相关产物。
  切片仍整体读文件。按记录位置重新扫描可省去复制完整尾部数组，无法替代文件定位读。
- [统计](https://github.com/Halckon/Koven/blob/82d77fc2b5f0a68ffd754a3b552c511962a16aa3/bench/v1-repairs/programs/xsv_stats.py)由 27/81 到 81/81。
  按显式任务数重新统计各分块的数值前缀，保留正负零的行序，遇到 NaN 时按数值段保留位置。
  原版 debug 的有符号整数加法溢出会中止。4 个溢出对照只在 release 原版单列。
- 同一次 Cargo 构建的 xsv 命令和测试程序分别验证原版、修改前、修改后。
  44 条切片与 250 条统计原始用例均通过。另验字节记录 69、输出目标 5 和定长 16。
- [拓扑排序](https://github.com/Halckon/Koven/blob/82d77fc2b5f0a68ffd754a3b552c511962a16aa3/bench/v1-repairs/programs/tsort_stream_checks.py)保留直写。
  分离双流和输出文件各 24/24。合并管道和合并文件分别 8/24，各自未匹配项与旧版完全一致。
  显式宿主转接后两者各 24/24，伪终端两种入口各 4/4。复测严格路径两路 51/51。
- [编译器问题](https://github.com/Halckon/Koven/blob/82d77fc2b5f0a68ffd754a3b552c511962a16aa3/bench/v1-repairs/compiler-gaps.md)增加第 20 组闭包捕获，
  第 05 组补整数加法实参，第 18 组补枚举载荷验证。三组分别 8、10、6 条单文件与项目观测。
  4 次 UnsupportedNode、2 次 InvalidModel、2 次 UnsupportedNode 分别归入上述三组。
  本批不修改编译器，不运行性能或全量门禁。

## 原生 Linux x86_64

[Actions 52489286307](https://github.com/Halckon/Koven/actions/runs/52489286307) 用 8c3e633e1 验证 79da5096e。
已核对三份提交身份和 [回执 18132370724](https://github.com/Halckon/Koven/actions/runs/52489286307/artifacts/18132370724) 的 SHA-256
`1bb2f2fe237b72d861e15aa7249d6cbedc374c061f7d249b9f3bc1f63d5f136e`。
原版 44 条切片及 250 条统计，补充切片 280 条、索引 9 组、统计 81 条均匹配。
合并管道、合并文件原生各 8/24，显式宿主转接各 24/24，伪终端各 4/4。
核实 311 份 Koven 源码、142 份驱动和 24 条编译器观测。此时 20 组均有双端代表用例。
4 个 release 专用溢出样例未计入 Linux debug 验证。

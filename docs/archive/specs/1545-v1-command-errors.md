# SPEC-1545：V1 命令行文件错误与标准输入

> **性质**：实施合同 · **状态**：done · **读取时机**：核对命令行输入错误与编译器内部错误的复核范围 · **唯一真源**：本批范围与验收记录

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | KOV-P6-1545 |
| 所属 Phase | 6，真实程序复写与定向回放 |
| 语言规范 | [Guide v0.103](../../guide/README.md)，无合同变化 |
| 批准依据 | 用户要求优先复写、定位绕路及缺口，复用原始测试，独立验证两端 |
| 前置 Spec | [SPEC-1544](1544-v1-clox-and-ties.md) |

## 范围

复用 sbase cat、tsort 和 Go countwords。比较路径错误、混合输入和流行为，保留各宿主边界。
对照已有编译器问题的最小源码，补充尚未在原生 Linux 运行的所有权检查例子。
不修改编译器、标准库、Guide 或冻结语料。

## 验收

- [x] 对照各命令修正前后的进程状态与双流。
- [x] 核实原生 Linux 回执。

## 本机验收

使用主干 `fcafd69b3` 的 macOS ARM64 编译器，sbase `52f075d1` 和 countwords `d8c5cf3a`。
在[独立导出目录](https://github.com/Halckon/Koven/blob/82d77fc2b5f0a68ffd754a3b552c511962a16aa3/bench/v1-repairs/README.md#文件错误与目录标准输入)定向回放。

- cat 原有 33、60、11 条均匹配。新增严格路径和目录输入 28/56 提高到 56/56。
- tsort 字节 12 条与图 12 条均通过两种模式。新增路径两种模式各 36/51 提高到 51/51。
- countwords 的 22 条原输入、18 条扩展及目录输入匹配。开放管道和不可读描述符边界见[核查表](https://github.com/Halckon/Koven/blob/82d77fc2b5f0a68ffd754a3b552c511962a16aa3/bench/v1-repairs/coverage.md)。未复跑十倍语料。
- [P0 补充复测](https://github.com/Halckon/Koven/blob/82d77fc2b5f0a68ffd754a3b552c511962a16aa3/bench/v1-repairs/compiler-gaps.md#p0-最小复现)的 16 份源码分别做单文件和项目验证。
  18 次复现内部错误，14 次对照运行。03 已有双端结果，本次不重复。未修改编译器。

## 原生 Linux x86_64

[Actions 52484178817](https://github.com/Halckon/Koven/actions/runs/52484178817) 用 f9a083d50 验证 acab118c6。
已核对三份提交身份和 [回执 18128378496](https://github.com/Halckon/Koven/actions/runs/52484178817/artifacts/18128378496) 的 SHA-256
`f60493f82b481dab7ec16e6ec341b0bcda7f23c3f92266a6e0984037984c5427`。
cat 严格 56 项、tsort 两种模式各 51 项，countwords 22 条、18 条及目录输入匹配。
两命令的宿主诊断各匹配 2/5，指向文件的链接、循环链接与超长名称仍不一致。
P0 的 32 条补充复测与本机逐条一致，18 次复现内部错误，14 次对照运行成功。

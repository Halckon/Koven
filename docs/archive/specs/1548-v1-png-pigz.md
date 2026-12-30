# SPEC-1548：V1 PNG 交错写回与 pigz 列表

> **性质**：实施合同 · **状态**：done · **读取时机**：核对 PNG 交错和压缩文件列表 · **唯一真源**：本批范围与验收记录

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | KOV-P6-1548 |
| 所属 Phase | 6，真实程序复写与定向回放 |
| 语言规范 | [Guide v0.103](../../guide/README.md)，无合同变化 |
| 批准依据 | 用户要求优先复写、定位绕路及缺口，复用原始测试，独立验证两端 |
| 前置 Spec | [SPEC-1547](1547-v1-leveldb-snapshot.md) |

## 范围

对照 libpng 的 pngtest 与 PNGSuite，原样保留图像头、像素和交错方式。保持单参数只读。
核对 pigz 的文件列表，记录输出、退出与文件副作用以及尚需宿主传入的信息。
不修改编译器、标准库、Guide 或冻结语料。

## 验收

- [x] 核对原版样本、Adam7 各遍与已有 PNG 对照。
- [x] 核对列表和现有压缩管线。
- [x] 核实原生 Linux 回执。

## macOS ARM64

编译器取 main fcafd69b3，Release 摘要前缀 cd127a697c582f94。
[运行步骤](https://github.com/Halckon/Koven/blob/82d77fc2b5f0a68ffd754a3b552c511962a16aa3/bench/v1-repairs/README.md#png-交错写回和-pigz-列表)与[范围](https://github.com/Halckon/Koven/blob/82d77fc2b5f0a68ffd754a3b552c511962a16aa3/bench/v1-repairs/coverage.md#png-和-pigz-增量)。
libpng cd08bc1a 的 157 张原图、75 张生成图和两项 CTest 均通过。
旧版 93 张交错图丢失交错标志。复写改为逐遍重排样本和滤波，保持单参数只读。
四张固定图的计时前置核对通过，排除展平图像的旧版，未计时。

pigz fe4894f5 原版与复写各 13 组配方、逐段各 54 条命令。
原来 42 条列表检查均不匹配，现均通过。另验 9 条目录与链接、12 条目标保护、
11 组严格解压报错顺序、16 组坏流、13 组 PNG 错误、5 组退化码表和合法单符号流。
复验 22 条压缩命令、4 条互通管道和原有 DEFLATE 驱动。1460 项探索对照仍有 7 项系统诊断措辞差异。

[编译器第 22 组](https://github.com/Halckon/Koven/blob/82d77fc2b5f0a68ffd754a3b552c511962a16aa3/bench/v1-repairs/compiler-gaps.md#第-22-组的最小复现)有 10 次构建拒绝与 12 次对照运行。
第 21 组 Linux 回执已归档。未改动语言合同，不以本批代替其他程序回放。

## 原生 Linux x86_64

[Actions 52495875303](https://github.com/Halckon/Koven/actions/runs/52495875303) 用 93d8f735c 验证 cd164077c。
已核对三份提交身份和 [回执 18134791302](https://github.com/Halckon/Koven/actions/runs/52495875303/artifacts/18134791302) 的 SHA-256
`a3fabe609bfb6447f9463a1afc16bfeace9e119ae6bf53b43a64aa7f63af0ae8`。
已核对 313 份源码、150 份驱动、232 张图、两项 CTest、压缩命令和第 22 组的 22 条编译器观测。
原生 Linux 原版与复写均执行 12 组配方和 51 个独立阶段。缺少 compress，LZW 管道一组明确跳过。

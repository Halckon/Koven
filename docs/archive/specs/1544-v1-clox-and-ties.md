# SPEC-1544：V1 clox 交互标量与同键行选择

> **性质**：实施合同 · **状态**：done · **读取时机**：核对交互错误后的捕获、同键去重与宿主差异 · **唯一真源**：本批范围与验收记录

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | KOV-P6-1544 |
| 所属 Phase | 6，真实程序复写与定向回放 |
| 语言规范 | [Guide v0.103](../../guide/README.md)，无合同变化 |
| 批准依据 | 用户要求优先复写、定位绕路及缺口，复用原始测试，独立验证两端 |
| 前置 Spec | [SPEC-1543](1543-v1-command-inputs.md) |

## 范围

复用 1538 的 clox 交互和捕获检查。只考察原版实际写入的标量。
不读取无效对象，不让闭包保留已离开作用域的临时对象，不改变 Koven 编译器、Guide 或标准库。
对照 1540 遗留的两个 `sort -nu` 样本，分开记录数值键是否一致、同键代表行是否相同。
不根据宿主 `qsort` 的偶然顺序硬编码行号。

## 验收

- [x] 先复现异常后读写、后续作用域复用以及同键选择差异。
- [x] 复跑固定的交互、录制和原始文件对照，分别记录活跃和失活位置的结果及代价。
- [x] 复核 sbase 与本机 C 排序的同键行为。保留原版和候选的完整差异。
- [x] 核实原生 Linux 回执。

## macOS ARM64 定向验收

以累计复写 `4ca0fedde` 和主干 `fcafd69b3` 的 Release 编译器为基线。导出目录含
311 份 Koven 源码及 136 份 Python 驱动。未修改编译器、标准库、Guide 和冻结语料。

- clox `71981404` 的[开放捕获](https://github.com/Halckon/Koven/blob/82d77fc2b5f0a68ffd754a3b552c511962a16aa3/bench/v1-repairs/clox/captures.py)从 31/32 到 32/32。
  唯一改变的历史输入为 `inactive/reused`，异常后第二个局部位置由另一个作用域写入 9，
  调用原闭包时读取 9。额外保存可复制标量，遇到对象立即清除旧标量。保留的槽随使用过的
  位置增加，表达式栈、离开作用域和返回路径也要维护记录，未做计时。
- [失活槽补充组](https://github.com/Halckon/Koven/blob/82d77fc2b5f0a68ffd754a3b552c511962a16aa3/bench/v1-repairs/clox/inactive.py)的 22 项逐条比较 C 及两种 Koven 入口，
  另 5 项只核对两个 Koven 入口。复核时发现 `for(;;)` 的合成条件会覆盖捕获值，
  又发现节点 0 同时表示显式 nil。现用 -1 表示缺失子句，保留 nil 的实际求值。
  同时核对父类类型错误及方法压栈时的标量失效。三组最初的对象负控及两个新增对象负控
  均未要求 C 读取失效对象。
- 固定 285 项的逐条结果与 1538 相同，279 条匹配，包含全部 125 个原版文件。
  103 组独立交互中实时匹配 85，录制匹配 103。无损字节和行尾仍受标准输入接口限制。
  伪终端和三种读行边界已核对。各组有重叠。
- [编译器问题第 19 组](https://github.com/Halckon/Koven/blob/82d77fc2b5f0a68ffd754a3b552c511962a16aa3/bench/v1-repairs/compiler-gaps.md#第-19-组的复现与定位)与可变接收者有关。
  在 Map 字段上直接删除会在构建阶段被拒绝。传入独立的 inout 形参即可运行。
  复测单文件和项目的直接与替代写法。此处仅记录失败和绕路，不修改内核。
- sbase `52f075d1` 的 85 个数值键对照匹配。核对 1540 排序相关源码和二进制，复用同一编译结果。
  [同值选择](https://github.com/Halckon/Koven/blob/82d77fc2b5f0a68ffd754a3b552c511962a16aa3/bench/v1-repairs/programs/sort_representative_checks.py)复现 `sort/152` 与 `sort/154`。
  52 条输入中 12 条完整匹配，40 条仅代表行不同。全部上游结果与使用同一行布局的
  [宿主 C 对照](https://github.com/Halckon/Koven/blob/82d77fc2b5f0a68ffd754a3b552c511962a16aa3/bench/v1-repairs/sort_representative.c)一致。只覆盖键全部相同的输入，
  不据此推断混合键或其他宿主的代表行。

## 原生 Linux x86_64

[Actions 52481902181](https://github.com/Halckon/Koven/actions/runs/52481902181) 用 fd5804dbf 验证 2bf33b9ba。
已核对三份提交身份和 [回执 18126909337](https://github.com/Halckon/Koven/actions/runs/52481902181/artifacts/18126909337) 的 SHA-256
`d60472e7d4bd35d5128b37f0aeabf591d6b1d157d3083a133a9fbb348db1c6f4`。
clox 录制回放 103 条、捕获 32 条、槽位对照 27 条和 Map 字段删除 4 次观测均与本机一致。
85 条数值键对照均匹配。同键代表行 52 条在 Linux 全符，本机仅 12 条完全相同。
两端上游各自与宿主 qsort 一致，Koven 两端选中的行相同。

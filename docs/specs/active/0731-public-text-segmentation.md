# SPEC-0731：公开 String 文本分段与十进制解析

> **性质**：交付合同及验收账本 · **状态**：in-progress · **读取时机**：验证公开 String 分段与整数解析 · **唯一真源**：本页交付边界和证据

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2、4 |
| 基点 | `9ffb63d766cabfa755d38098b565d8d33eedc2f5` |
| 路线图 | [L5](../../roadmap/by-stage.md#p4-文本与-io)、[V2](../../roadmap/by-stage.md#p5-验收与发布) |
| 前置 Spec | [SPEC-0368](0368-text-byte-foundation.md)、[SPEC-0556](../../archive/specs/0556-f6-extension-binding-machine-proof.md) |

`koven.text.lines` 和 `split` 复用宿主对可信标准源码的现有授权。精确匹配 Borrow String 接收者、
拥有型 `Array<String>`，并在 `split` 上绑定真实的内建 Result 和标准 TextError。原有四个操作继续
使用已有签名匹配器，两种新签名在旧域中仍归 `Other`。

分段与 `parseLong` 沿用已验证的 Koven 标准源码和现有可信字节操作。分段返回独立数组及字符串。
十进制解析在检查范围前验证完整词法形状，首错以字节偏移返回，解析后源 String 仍可用。

## 当前基点复验

- 原始 `z06_text_lines_split` 两入口的 check/run 均以 L0148 为首个诊断。主干编译器与
  `736d8035` 在编译器 workspace 和原始语料输入逐字节一致，复用其构建执行四条命令。
  基线回执 SHA-256 为 `19603bc32d170a7d7bf8e198d95c85e51196e592f18ea58e187183b852bd77da`。
- 两入口原样 `z06` 均通过 check、build、run，运行精确输出 `text-ok\n`。另外两入口验证
  CRLF、孤立 CR、尾行、UTF-8、NUL、空字段和空分隔符。12 条命令回执 SHA-256 为
  `d1f696f63ff1e41a0bada46d0e0ee6677dbd68ceb75bc462b9724949e575e1b0`。
- 可信文本前端回归通过 12 项。原始探针只晋升 z06，静态能力登记由 148/164 更新为 149/164。
  原始 #512 双宿主历史数字与现行登记各自保留。
- 标准源码资产与分段、整数解析两项原生回归通过。 `checkedPlus` 原生溢出和分配失败回归通过。D10 两个原项目形态的账本统计一致，保留完整的
  逐源和全量断言。真实项目审计用例在自有测试线程上使用 16 MiB 栈，采用默认环境复验通过。
  Conformance 静态审计三项通过。正式双宿主候选 CI 待验。

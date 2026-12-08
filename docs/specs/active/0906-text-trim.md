# SPEC-0906：koven.text trim 系列

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护 `trim`/`trimStart`/`trimEnd` · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2、4 |
| 语言规范 | [Guide 13 文本接口表](../../guide/13-program-runtime-standard-library.md) |
| 启用账本 | [v0.67](../../archive/migrations/v0.67-enablement.md) |
| 路线图 | L5 |
| 前置 Spec | [SPEC-0886](0886-text-queries.md) |

用户于 2026-12-08 裁定：空白集合对齐 Kotlin `Char.isWhitespace`，返回复制的新 `String`。集合经 JDK
`Character.isWhitespace || Character.isSpaceChar` 逐码点枚举核对为 U+0009–000D、U+001C–0020、U+00A0、U+1680、
U+2000–200A、U+2028、U+2029、U+202F、U+205F、U+3000，共 25 个，不含 U+0085 与 U+200B。

## 实现

- 标准库 `koven/text/text.ko`：私有 `textWhitespaceAt` 按 UTF-8 编码识别空白 scalar 并返回其字节数；
  `textTrimStartOffset` 正向跳过，`textTrimEndOffset` 借既有 `scalarBoundary` 回退到 scalar 起点后反向跳过，
  不越过起始偏移。三个公开成员都以 `textCopySlice` 复制结果，源保持有效。
- 前端：`BoundTextExtensionKind` 增加 `Trim`/`TrimStart`/`TrimEnd`，与 SPEC-0886 一样在 F6 证明的封闭签名集合之外
  按“无参数、返回 String”精确闭合。不改 F6 内核与其 Kani/Lean 证明。
- 后端无变化：调用按普通标准源函数降级。

## 非目标

自定义谓词或字符集的 `trim { }` 重载、`trimIndent`/`trimMargin`、Char 迭代、`StringBuilder`、返回 `StringView`（TX1）。

## 验收

- Phase 4：`native_cli text_trim` 2 项，单文件与 project 双入口——ASCII 空白（含 CR/LF/Tab）、多字节空白
  U+3000/U+00A0/U+2028/U+205F/U+1680/U+2029、集合边界 U+001C 与 U+2007 被去除、U+0085/U+200B 与同前导字节的
  U+2010/U+2030 保留、全空白与空串得空串、源 String 字节长度与内容不变；未导入时 `check` 失败。
- 回归（低负载）：native_cli 323、project_cli 43、range_project_cli 50、check_cli 15、frontend 与 lang-lsp 全量、codegen `text_extension` 18 通过；D10 项目范围夹具按新增 std 调用更新计数（text.ko 声明 +6、loan 与实参合同各 +37、绑定 +10，逐项可解释）；clippy、fmt、尺寸门、check_docs、脚本单测通过；conformance 0 regression／0 unexpected_pass。

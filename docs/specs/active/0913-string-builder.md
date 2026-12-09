# SPEC-0913：koven.text StringBuilder 与 buildString

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护 `StringBuilder`、`buildString` 或受信构造闸门 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2、4 |
| 语言规范 | [Guide 13 文本接口](../../guide/13-program-runtime-standard-library.md) |
| 启用账本 | [v0.69](../../archive/migrations/v0.69-enablement.md) |
| 路线图 | L5 |
| 前置 Spec | [SPEC-0912](0912-inout-lambda-parameters.md) |

## 实现

- `koven/text/text.ko` 声明 `class StringBuilder(private var bytes: MutableList<UByte>)` 与 `buildString`。
  追加逐字节复制合法 String 的 UTF-8；Char 与数值重载经插值转为 String 再追加。
  `toString` 逐字节复制到独立 `Array<UByte>` 再经 `textCopyBytes`（运行时再校验一次 UTF-8）。
  `clear` 以空缓冲整体替换字段：字段上的 `MutableList.clear()` 尚未进入后端准入。
- 前端受信构造闸门（`construction.rs` 的 `is_trusted_text_only_construction`）：声明位于受信 text 源、
  名为 `StringBuilder` 的 class 只能在受信 text 源内构造，否则 L0143。private 字段阻止读取存储；
  move-only 阻止从 inout 视图复制。闸门不触及 F6/Kani 内核与 codegen。

## 非目标

新增内建类型身份；免校验的 toString 原语；`append(Boolean)`、`append(Any?)`、`insert`/`reverse` 等
其余 Kotlin 成员；`"${builder}"` 的 Display 一致性。

## 验收

`native_cli string_builder` 4 项，单文件与 project 双入口：多字节追加、`byteLength`、`clear` 后重用、
`toString` 快照不受后续追加影响、空 builder；Char 与十种数值重载的文本；类型可写入签名并以 `inout`
转交；JSON 诊断确认用户构造与 lambda 内另造替换均为 L0143、复制为 L0133、读取存储失败。

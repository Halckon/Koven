# SPEC-0886：koven.text 字节级查询与 parseInt

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护 `startsWith`/`endsWith`/`contains`/`indexOfBytes`/`parseInt` · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2、4 |
| 语言规范 | [Guide 13 文本接口表](../../guide/13-program-runtime-standard-library.md) |
| 启用账本 | [v0.62](../../archive/migrations/v0.62-enablement.md) |
| 路线图 | L5 |

用户于 2026-12-06 裁定：Kotlin 名 `startsWith`/`endsWith`/`contains`，索引类命名 `indexOfBytes` 返回 UTF-8 字节偏移，
另加 `parseInt`。

## 实现

- 标准库 `koven/text/text.ko`：私有 `textBytesMatch`/`textIndexOf` 以 `textByteAt` 逐字节比较；合法 UTF-8 自同步，
  字节匹配与 scalar 匹配一致，匹配偏移必在 scalar 边界。`parseInt` 复用 `parseLong` 后按 Int 值域判定 OutOfRange。
- 前端：`BoundTextExtensionKind` 增加四个可信扩展身份，与 `Lines`/`Split` 一样在 F6 证明的封闭签名集合之外按
  精确签名闭合（三个 `(String) -> Boolean`，一个 `(String) -> Int`）；`TextExtensionReturn` 增加 `Boolean`。
  不改 F6 内核与其 Kani/Lean 证明；旧单文件 checker 与 `split` 一样不绑定。
- 后端无变化：调用按普通标准源函数降级。

## 非目标

UTF-16/Char 下标的 `indexOf`、`lastIndexOf`、忽略大小写、`trim`、Char 迭代与 `toInt()` 成员形（见 TX 步骤）。

## 验收

- Phase 4：`native_cli text_queries` 2 项——多字节文本的前后缀、字节偏移、空模式，`parseInt` 的 Int 两端、越界、
  非法字符与缺位；未导入时 `check` 失败。
- 回归：frontend 全量 0 失败；native_cli 315、project_cli 43、codegen `text_extension` 18、lang-lsp 全量通过；
  workspace clippy/fmt、尺寸门禁、check_docs 与 conformance 脚本测试通过。

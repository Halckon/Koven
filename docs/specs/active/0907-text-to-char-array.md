# SPEC-0907：koven.text toCharArray

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护 `toCharArray` · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2、4 |
| 语言规范 | [Guide 13 文本接口表](../../guide/13-program-runtime-standard-library.md) |
| 启用账本 | [v0.68](../../archive/migrations/v0.68-enablement.md) |
| 路线图 | L5 |
| 前置 Spec | [SPEC-0906](0906-text-trim.md) |

用户于 2026-12-08 裁定：`StringView` 落地前以 `toCharArray(): Array<Char>` 提供 Char 迭代。

## 实现

- 标准库 `koven/text/text.ko`：私有 `textScalars` 先按非续字节数确定 scalar 个数并以占位元素建数组，再一次遍历
  按一至四字节 UTF-8 形式解码、以下标替换填充，整体 O(n)。String 总是合法 UTF-8，`Char(code)` 不会 abort。
- 前端：`BoundTextExtensionKind` 增加 `ToCharArray`，`TextExtensionReturn` 增加 `CharArray`；签名收集器把
  `Array<String>`/`Array<Char>` 判定合并为按元素内建类型判定。仍在 F6 证明集合之外精确闭合，不改 F6 内核。
- 后端无变化。

## 非目标

`for (c in text)` 直接迭代 String、按下标取字符、`chars()` 惰性序列、UTF-16 视图、`StringView`（TX1）。

## 验收

- Phase 4：`native_cli text_to_char_array` 2 项，单文件与 project 双入口——一至四字节 scalar（`a`、`é`、`中`、`😀`）
  与 Tab 的码点和回显、空串得空数组、改写结果元素后源 String 不变；未导入时 `check` 失败。
- 本地低负载回归（2026-12-08）：fmt、clippy `-D warnings`、尺寸护栏、scripts 单测、lang-frontend、codegen text_extension 18、lang-lsp、check_cli 15、project_cli 43、range 50、native_cli 325、conformance regression 0 / unexpected_pass 0 全部通过；D10 夹具（`--features d10-catalog-experiment`）通过。
- D10 计数说明：text.ko 绑定数 +5（预估 +6），实测值已逐项入夹具，差异不影响语义；`bootstrap_tests::path_link_and_process_failures_are_distinct` 在 feature 组合下栈溢出为基线既有问题（bd1ed0c3b 可复现），CI 不跑该组合。

# SPEC-0938：标准错误类型实现 Display

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护 `IoError`、`TextError`、`ParseError` 的 `Display` 文本或 `main(): Result<Unit, E>` 错误类型时 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 待确认 | Guide 启用版本号与文案合同（见下文“待确认”） |
| 所属 Phase | 2（标准源 `Display` 准入）、4/5（native 格式化与 Result 进程入口） |
| 语言规范 | 新合同，需独立 Guide 版本启用；当前分支只改 Guide 13 正文，尚未升版 |
| 路线图 | L1（`Display`）、L21（main 返回 `Result<Unit, E>`） |
| PR | #808 |

## 为什么是新合同

Guide v0.74 评审（#806，`D-NEW-1`）建议标准错误类型实现 `Display`。#806–#809 评审汇总裁定：公开
`Display` 文本和扩大 main 可用的错误类型属于**新合同**，不是 v0.74 勘误。因此须对齐当前 Guide，
单独确认版本号与启用，不随 #806 的纯文档勘误合入。

## 合同

- `koven.io.IoError : Display`，`toString()` 为 `"<operation>: <description>"`；不拼入可空 `path`。
- `koven.text.TextError : Display`：
  - `InvalidUtf8(offset)` → `"invalid UTF-8 at byte <offset>"`；
  - `InvalidRange` → `"invalid byte range"`；
  - `NotScalarBoundary` → `"byte offset is not on a scalar boundary"`；
  - `EmptySeparator` → `"separator must not be empty"`。
- `koven.text.ParseError : Display`：
  - `InvalidDigit(offset)` → `"invalid digit at byte <offset>"`；
  - `MissingDigits` → `"missing digits"`；
  - `OutOfRange` → `"integer out of range"`。
- 因此三者都可作 `main(): Result<Unit, E>` 的 `E`（Guide 13 的 `E : Display` 约束），也满足 `<T : Display>` 上界。

## 待确认

1. 启用的 Guide 版本号：取决于与其他升版 PR（SPEC-0935 #833、SPEC-0930 #822）的合入顺序。
2. 上述 `toString()` 文案即为稳定合同，启用后修改须再走 Guide 版本。

## 非目标

- 不恢复 #800 删除的 D10 实验测试、计数或 feature。
- 不把可空 `path` 拼入 `IoError.toString()`：借用 `String?` 的窄化 lowering 尚未接入。
- 不修复“对标准源调用直接用 `?`”（如 `File.readText(...)?`）报 UnsupportedNode 的既有缺口：main 上同样存在，属 refine 范围。真实库调用的对照因此经普通函数原样返回 `File.readText` 的结果，再在 main 中用 `?`；错误仍由真实库调用产生。

## 验收

| 项 | 证据 | 结果 |
|---|---|---|
| 刷新基线 | 合入 main（含 #800）；`d10_project_scope_tests.rs` 保持删除，无 D10 内容 | 完成 |
| `<T : Display>` 泛型格式化与三类错误文本 | `lang-cli/tests/native_cli/std_errors_display.rs`（单文件 + 项目） | 本机未能判定：本机每个新生成的可执行文件首次启动需约 10 秒系统安全检查（clang 编译的 C hello 同样如此），超出测试 10 秒上限；以 CI 为准 |
| 真实库调用经 `?` 传播到 main | 同上 `main_result_accepts_io_error_directly`：空目录中 `File.readText` 读不存在的文件，断言退出码 1、stdout 为空、stderr 精确为 `error: File.readText: file or parent directory not found` | 本机通过（单线程） |
| `TextError`/`ParseError` 经 `?` 到 main | 同上 | 本机通过（单线程） |

# ADR-0044：project manifest 的语言版本字段

> **性质**：架构决策记录 · **状态**：accepted · **读取时机**：任务涉及 `project.toml` 语言版本字段时 · **唯一真源**：本 ADR

## 状态

accepted

## 接受依据

2026-12-07 用户对 Z8（V6 发行前置）给出明确裁定：字段写作 `[project] language-version = "1"`；缺失时按 v1 处理，
在 stderr 输出 warning，退出码不变。本 ADR 局部扩展 [ADR-0022](0022-minimal-project-manifest-source-discovery.md)，
其余决定不变。

## 背景

ADR-0022 的 version 1 manifest 拒绝一切未知字段。v1.0 发行需要在 manifest 中声明项目针对的语言版本，
使未来版本能在不猜测的前提下区分旧项目；v1 只有一个语言版本，不按版本切换任何语义。

## 决策

- `[project]` 新增可选字段 `language-version`，值为字符串；v1 编译器只接受 `"1"`。manifest 的
  `schema = "koven.project"`、`version = 1` 不变：新增的是可选字段，已有 manifest 含义不变。
- 取值不是字符串时报既有字段类型错误；是字符串但不是 `"1"` 时报 project operational error，消息列出本编译器
  支持的全部取值（当前仅 `"1"`），不产生 Koven `Ldddd` 诊断。
- 缺失时按 `"1"` 处理。`build`、`run`、`check` 在人类可读消息格式下于 stderr 输出一行 warning，建议补写该字段；
  退出码与其余输出不变。JSON 消息格式不输出该 warning，避免破坏机器可读流；`source-set` 导出与 LSP 接受该字段但
  不输出提示。
- 不按版本切换任何语义，不引入依赖声明或依赖解析。

## 替代方案

### `edition = "2026"`

对齐 Rust 的年份 edition；Koven 命名优先对齐 Kotlin（`languageVersion`），故未采用。

### 静默按 v1 处理

不满足 Z8 “缺失时给出提示”的要求。

## 后果

收益：

- v1.0 之后的版本可以按字段区分项目，不依赖猜测；
- 拼错或不支持的版本在构建前即被拒绝，并列出可用取值。

代价与风险：

- 只认识 ADR-0022 原始 schema 的旧工具会把该字段当作未知字段拒绝；
- 未写该字段的现有项目在人类可读输出中多一行 warning。

# SPEC-0898：project manifest 语言版本字段

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护 `project.toml` 的 `language-version` · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | CLI / project |
| 架构决策 | [ADR-0044](../../adr/accepted/0044-project-language-version.md) |
| 路线图 | V6（Z8） |

## 范围

- `lang-cli` manifest 解析：接受 `[project] language-version`，只认 `"1"`；其他字符串报 operational error 并列出支持取值。
- 缺失时 `build`/`run`/`check` 在人类可读格式下于 stderr 输出一行 warning，退出码不变；JSON 格式不输出。
- `lang-lsp` 的 workspace manifest 解析本就忽略未知字段，无需改动即接受该字段。
- 仓库内的示例与测试 manifest 补写 `language-version = "1"`，使原有“stderr 为空”的断言继续成立。

## 非目标

按版本切换语义；依赖声明。

## 验收

- manifest 单元测试：合法 `"1"`、缺失、`"2"`（消息列出 `"1"`）、非字符串类型。
- CLI 测试：缺失时 `check`/`build` 成功并在 stderr 给出 warning；写明 `"1"` 时 stderr 为空；`"2"` 时失败。

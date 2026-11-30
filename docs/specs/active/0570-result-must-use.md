# SPEC-0570：Result 丢弃诊断

> **性质**：实现合同 · **状态**：in-progress · **读取时机**：实现或验收 Phase 2 Result 丢弃诊断时 · **唯一真源**：本片交付边界，语义以 Guide 为准

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | Phase 2 |
| 路线图 | L17 |
| 语言规范 | [Guide 09 · Result 必须被使用](../../guide/09-nullability-errors.md#result-必须被使用) |
| 前置 Spec | [SPEC-0349 内建 Result](../../archive/specs/0349-builtin-result-and-check.md) |

## 交付边界

在现行 Guide v0.47 下，Unit 类型检查以宿主授权的内建 Result 声明身份识别丢弃的值。
L0171 标出丢弃位置，提示用 `?` 传播、用 `when` 处理，或绑定到局部 `val`。
普通语句及控制分支的丢弃沿既有 statement use；Unit lambda 的尾表达式沿 callable
返回期望判断。显式 return、参数、初始化和 when subject 等继续是值用途。
N08 的传播类型、所有权和 lowering 由各自交付承接。

## 验收

- 单文件和项目的 Phase 2 入口对同一源码返回相同码、范围和三种处理提示。
- 覆盖普通语句尾、非尾、分组、if/when 控制分支、Unit lambda 尾和非尾。
- 保留显式处理、意图忽略的局部绑定、作为值传入或返回、Result 尾值推导与非 Result 语句。
- 基点为 `5d9796386b09a5a513270e3e1a468f542920c33d`。本地检查与远端双宿主证据分开记录。

## 本地证据

macOS arm64、Rust 1.96.0、LLVM 21.1.8，使用独立工作树 target。

| 检查 | 结果 |
|---|---|
| `cargo test --offline -p lang-frontend -p lang-cli --test builtin_result --test lambda_completion --test control_branch_join --test diagnostic_model --test check_cli` | 45 项通过，CLI 同时验证 single/project 的主范围和帮助 |
| 单独重放 conformance 的 `p16b_result_string`、`p37_is_generic_case`、`raii_state_machine`、`varint_codec` | 四项在两个入口均按强 oracle 通过 |
| 独立复核 | 修正了显式 Result 构造、Elvis 的 Nothing? 右侧以及重载候选共有诊断的遗漏，复核交集逻辑通过 |
| 格式、静态检查及文档 | 全仓 fmt、定向 frontend Clippy `-D warnings`、同一尺寸规则的批量对象读取复验、文档门禁和 diff 检查通过 |
| 正式双宿主 CI | 待运行 |

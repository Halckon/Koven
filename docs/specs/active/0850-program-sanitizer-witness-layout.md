# SPEC-0850：V1 程序 sanitizer 见证绑定入口布局

> **性质**：证据合同和验收账本 · **状态**：in-progress · **读取时机**：核对 V1 程序见证与公开入口布局时 · **唯一真源**：本片实施与验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 5、6 |
| 前置 Spec | [SPEC-0812](0812-linux-program-sanitizer-evidence.md) |
| 路线图 | [V3、V6](../../roadmap/by-stage.md#p5-验收与发布) |

原始 raii_state_machine、varint_codec、word_count 的 ASan 定向见证必须对应当次布局。
单文件使用原始声明名，项目布局对同一源码前置 app 包名。导出摘要和离线发布复核共用
相同识别规则，继续要求已登记方法唯一。原始 IR 与实际插桩 IR 核验沿既有流程。

## 验收

在现有合流快照上，两个使用错误包名的词频见证均被放行。回归覆盖原始两布局的见证，
并验证录入错误包名时导出摘要和离线复核均拒绝。相关 Python 验收 18 项全部通过。独立复审
核对 8 条历史导出见证，它们在对应布局唯一匹配，并在相反布局拒绝。正式 Linux ASan/LSan
仍由 CI 执行。

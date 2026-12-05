# SPEC-0854：Linux 程序证据核对导出测试命令

> **性质**：证据合同和验收账本 · **状态**：in-progress · **读取时机**：离线复核 Linux V1 程序验收归档时 · **唯一真源**：本片实施与验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 6 |
| 前置 Spec | [SPEC-0812](0812-linux-program-sanitizer-evidence.md)、[SPEC-0850](0850-program-sanitizer-witness-layout.md) |
| 路线图 | [V3、V6](../../roadmap/by-stage.md#p5-验收与发布) |

程序 IR 导出与离线发布复核使用同一精确测试命令。离线核验同时确认实际命令、
测试回执、checkout 和导出路径与仓库合同一致，然后才计入程序布局。

## 验收

针对不相关命令的离线回归由原样放行改为拒绝。#512 原始归档的命令记录逐项
匹配，raii_state_machine 和 varint_codec 的单文件与项目布局仍通过离线检查。
本地未执行 sanitizer。

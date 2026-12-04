# SPEC-0700：包装具体错误值的可执行教程

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：维护公开文本 API 示例时 · **唯一真源**：本片教程验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 6 |
| 基点 | `9ffb63d766cabfa755d38098b565d8d33eedc2f5` 的联合候选 |
| 路线图 | [V5](../../roadmap/by-stage.md#p5-验收与发布) |
| 前置 Spec | [SPEC-0731](0731-public-text-segmentation.md) |

[可执行示例](../../tutorials/koven-tour.md#parse-setting)。配置示例把原 ParseError 放进含行号的 SettingError。逐层匹配业务变体和解析原因，核对非法字节偏移、无数字、溢出与非正数业务分支。
单文件源码 SHA-256 为 `9b3aea4c39ba31f70921c5af7c024db5dfa7fcf04b67ed68c86f0000920d3162`。

复用已冻结的 macOS 与 Linux CLI，单文件和项目均通过 build、产物执行、run，输出逐字节匹配。
项目回执 SHA-256 分别为 `8462f10345f14eff116a3dcc21c26a03598960481e36caa05c2faf00a228ae82` 和
`d09288c5d18465f0af0ba7ccce50f56165e831902162a88f713321eada8a7ed1`。原 22 个源码和合同逐项保持。
正式候选 CI 待验。

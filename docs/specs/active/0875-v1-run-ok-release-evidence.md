# SPEC-0875：v1 正常返回探针批次的发布证据

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：核对正常返回探针的 Linux 归档 · **唯一真源**：本批归档与覆盖

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4、6 |
| 路线图 | [V3、V6](../../roadmap/by-stage.md#p5-验收与发布) |
| 前置 Spec | [SPEC-0872](0872-v1-run-ok-probe-batches.md)、[SPEC-0812](0812-linux-program-sanitizer-evidence.md)、[SPEC-0813](0813-actions-release-provenance.md) |

## 合同

`check_release_evidence.py --require-v1-probe-sanitizers` 读取 Linux sanitizer ZIP 的
`run-ok-probes/`。按候选 Git tree 核对探针选择、原始输入、项目变换与 stdout oracle，
校验 exporter、两套 sanitizer 的 LLVM、命令、worker 及进程结果。同一个可信 ZIP 的
必需成员须与复核目录逐字节相同，含缺少用户插桩见证的干净运行布局。

两布局均有用户 ASan 见证才计一个探针。发布分母为 150 个探针及 300 个布局（[SPEC-0884](0884-v2-feature-probes.md)
追加七个正常返回探针，原为 143/286；下文历史批次按当时分母记录）。
证据无效退出 1，覆盖不足退出 3。可信 Actions 入口使用同次 attempt 对账后的原始 ZIP
及可信摘要，探针模式另须验证 Linux 批次在 checkout 之后、归档上传之前成功完成。
批次中的 checkout HEAD 须等于该次测试提交。运行的 exporter 须对应同一工作目录的 Cargo
构建产物，checkout 与构建回执一并绑定到归档。显式传入 exporter 的本地回执可离线复核。
标准库输入从测试提交的 Git blob 取出，并逐字节对照布局归档中的对应源码。
可与能力、整程序模式同时启用。

## 验收

历史真实批次离线结果为 2/143 探针、4/286 布局，覆盖不足退出 3。移除或篡改只有
干净运行证明的 LSan 输出均退出 1。历史 PR #512 缺该 Linux producer，严格探针选项
以退出 1 拒绝，既有身份检查返回 0，既有能力和整程序严格检查返回 3。当前本地 exporter
首批证据归档通过 171 个成员的 ZIP 对账，报告 3/143 探针、6/286 布局。同一 exporter 的
第二批另有八个探针的十六个布局，第三批有六个固定栈探针的十二个布局。三次调用的去重本地
覆盖为 17/143 探针、34/286 布局。随后的补充批次含原始 p40，本地去重覆盖为
132/143 探针、264/286 布局，包含一组保留原始失败记录并逐布局核验的部分结果。
每批保留自己的源码、exporter 和归档摘要。
正式候选 Actions 同次回执及完整 V3 矩阵待验。

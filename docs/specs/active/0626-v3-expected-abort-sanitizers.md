# SPEC-0626：V3 原始预期 Abort 探针的 sanitizer 验收

> **性质**：验收合同及证据账本 · **状态**：in-progress · **读取时机**：核对 Linux 预期 Abort 子集 · **唯一真源**：本批执行与归档

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4、6 |
| 路线图 | [V3、V6](../../roadmap/by-stage.md#p5-验收与发布) |
| 前置 Spec | [SPEC-0266](../../archive/specs/0266-native-sanitizer-wiring.md)、[SPEC-0813](0813-actions-release-provenance.md) |

## 合同

Linux x86_64 上以候选 Rust exporter 导出三个现行原始预期 Abort 探针的两种布局。
对每个布局分别执行普通与 ASan 可执行文件。两次都须直接以 SIGABRT 结束，stdout 为空，
stderr 与登记消息和规范源码位置逐字节一致。ASan 的写入越界阳性对照须得到诊断，
干净对照须成功。预期 Abort 的终止路径未进入 LSan 退出扫描，字段记为 `not_run`。

`--require-v1-abort-sanitizers` 在可信 Actions 入口核对该 Linux 步骤在 checkout 之后、
归档上传之前成功，并将测试提交及同一个 ZIP 的摘要传给离线门禁。发布门禁逐项复算
原始输入、命令、原始与标记 LLVM、运行二进制及进程输出并再次绑定 ZIP 成员。覆盖分母
为三个探针、六个布局。证据无效退出 1，覆盖不足退出 3。

## 验收

已用当前候选语料重读历史真实 Linux 归档，三个探针、六个布局、219 个已校验成员
与原回执一致。当前候选在固定 Linux 上复用整程序构建的 Rust exporter，另运行原样三个
探针的六个布局，共十二次普通和 ASan 终止均匹配 SIGABRT 与原 stderr。本地 ZIP 已核验
219 个成员。正式同次 CI 及整矩阵待验。

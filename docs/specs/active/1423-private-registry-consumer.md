# SPEC-1423：私有 Registry 按锁获取与缓存复核

> **性质**：实施合同 · **状态**：in-progress · **读取时机**：核对本项范围和验收时 · **唯一真源**：本项交付与验收记录

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-P6-1423` |
| 所属 Phase | Phase 6 |
| 语言规范 | [Guide v0.100](../../guide/README.md)，无语言语义变化 |
| 批准依据 | 2026-12-26 用户确认在 #994 合并后推进 K02 缺失证据、P05 与 Registry，基点 `fd1f24972` |
| 前置 Spec | [SPEC-1420](../../archive/specs/1420-offline-registry-source-index.md) |
| 关联 ADR | [ADR-0051](../../adr/accepted/0051-locked-source-projects.md) |

## 目标与边界

以 G01 的索引和 tar 格式接入显式私有来源，复用 P05 解析与加载流程。校验精确来源、发布身份、撤回状态、归档与目录内容。无发布服务或公共源回退。

## 验收

- [ ] 示例库从 Git 切到指定 Registry，源码 import 保持不变，显式改锁后离线重建。缺包、拒绝访问、篡改、跨源或不完整输入不得覆盖旧锁。
- [ ] 合并候选的适用 CI 和独立门禁核对。

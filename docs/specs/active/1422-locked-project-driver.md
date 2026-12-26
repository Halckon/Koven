# SPEC-1422：按锁准备 Git 源码与只读项目图

> **性质**：实施合同 · **状态**：in-progress · **读取时机**：核对本项范围和验收时 · **唯一真源**：本项交付与验收记录

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-P6-1422` |
| 所属 Phase | Phase 6 |
| 语言规范 | [Guide v0.100](../../guide/README.md)，无语言语义变化 |
| 批准依据 | 2026-12-26 用户确认在 #994 合并后推进 K02 缺失证据、P05 与 Registry，基点 `fd1f24972` |
| 前置 Spec | [SPEC-1419](../../archive/specs/1419-pinned-git-snapshot.md) |
| 关联 ADR | [ADR-0051](../../adr/accepted/0051-locked-source-projects.md) |

## 目标与边界

接入显式解析、定向更新、按锁预取和构建。项目与工作区选择复用同一图。Git 取固定提交或显式解析分支和标签。保留 path 项目和编译器进程合同。

## 验收

- [ ] report → textkit → codec 的依赖层、可见性和执行结果一致。缺锁、换选择器、缺缓存、改内容或删除传递边时拒绝错误图。冷缓存按锁补齐，热缓存断网可用，读入口无副作用。
- [ ] 合并候选的适用 CI 和独立门禁核对。

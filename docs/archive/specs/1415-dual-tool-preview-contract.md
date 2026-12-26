# SPEC-1415：双工具候选归档离线校验

> **性质**：实施合同 · **状态**：done · **读取时机**：核对本项范围和验收时 · **唯一真源**：本项交付与验收记录

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | `KOV-P6-1415` |
| 所属 Phase | Phase 6 工具链 |
| 语言规范 | [Guide v0.100](../../guide/README.md)，无语言语义变化 |
| 批准依据 | 2026-12-26 用户批准六组首批并行开发，基于 `69654e12d` |
| 前置 Spec | [SPEC-0272](../../archive/specs/0272-preview-candidate-package.md) |
| 关联 ADR | 无 |

## 目标与边界

在不开放安装新格式的前提下验证 koven 和 kovenc 的同源同目标归档。

复用[现有归档校验](../../../scripts/check_preview_install.py)。v1 维持单工具入口。离线检查函数单独读取 koven.preview.v2，核对 binaries、files 和 provenance/build.json，要求双工具构建命令、独立摘要和可执行权限。

保留现行项目语义和安装边界，不改 E2/E3、E5、通用 C ABI 或 Registry 服务。

## 验收

- [x] [模拟包](../../../scripts/tests/test_preview_install.py)覆盖旧包、缺件、错配、权限丢失、字节损坏、重复二进制和来源记录失配。安装入口遇到 v2 时必须在解包和执行前停止。
- [x] [PR #994 实现候选](https://github.com/Halckon/Koven/actions/runs/51903510419) `d7258d5a6` 的双宿主 CI、Code CI Evidence v2、Kernel、F5 和 F6 通过。

## 本地验证

`python3 -B -m unittest scripts.tests.test_preview_install scripts.tests.test_preview_package scripts.tests.test_preview_manager` 共 82 项通过。离线校验只能证明包内记录自洽。真实双工具构建、签发、安装和激活留给 D02。

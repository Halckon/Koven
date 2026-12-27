# SPEC-1435：双工具 Preview 发行与版本切换

> **性质**：实施合同 · **状态**：done · **读取时机**：检查本项验收时 · **唯一真源**：本项交付与验收记录

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | `KOV-P6-1435` |
| 所属 Phase | Phase 6 |
| 语言规范 | [批准时 v0.101](../../archive/guides/v0.101/README.md)，[合流时 v0.103](../../guide/README.md)，无语言语义变化 |
| 批准依据 | 2026-12-27 用户要求推进 K02 评审、P06、D02 和 Registry，主干基点 `ce6924add` |
| 前置 Spec | [SPEC-1415](../../archive/specs/1415-dual-tool-preview-contract.md) |
| 发行合同 | [Preview](../../development/preview-candidate.md) |

## 目标与边界

复用 Preview 工具链生成、核验和管理同一构建的 koven 与 kovenc。保持旧版可用，验证新旧激活、失败回退与卸载。只生成候选，不发布到外部渠道。

## 验收

- [x] Linux x86_64 glibc 与 macOS arm64 对同一候选核验身份、独立安装、双入口行为、混合 PATH、新旧切换与回退，保留用户文件。
- [x] [PR #998 实现候选](https://github.com/Halckon/Koven/actions/runs/52132674572) `e0f6b376d` 的适用 CI、Code CI Evidence v2 和独立门禁通过。

## 验收记录

[发行说明](../../development/preview-candidate.md)定义两种包的读取范围与宿主证据。
本机协议与管理器测试覆盖同一构建选取两个产物、来源与执行权限、独立宿主依赖及旧包兼容性。
额外复现了仅包含驱动自身的 dyld 日志被误接收，修复后生产检查与离线回放均拒绝该输入。

复用 #996 运行 `52034351435`，在新版 `check_preview_release.py` 上带
`--require-dependency-preparation` 复核候选 `3e023b3da` 的两份 v1 实包及安装回执，
两端各 12 条命令通过。macOS 本机从 `ce6924add` 另行构建真实 v1，使用新管理器安装和激活成功。
新版接受旧归档的范围限于安装脚本与当前一致或匹配上述基点的 v1。
双宿主 CI 在同一候选上演练单工具目录和双工具目录切换，单工具目录复用本次编译器。

本机 macOS arm64 另用 `4be815b01` 双工具包与上述真实旧版共存。安装的 15 条命令和回执复核通过。
去掉驱动执行权限后激活失败，旧版保持有效。恢复权限并切换后，混合 PATH 下驱动仍调用配套编译器。
新旧版及回退后的同例输出一致，卸载保留用户文件。该次切换早于后续 CLI 修复和 #997 合流。

[PR #998 双宿主 Preview](https://github.com/Halckon/Koven/actions/runs/52113377771/attempts/2)
使用 `0b6814a9a`，源码树 `e78cffda2`。两个包及独立消费者回执均来自 attempt 2。
以 `check_preview_release.py --require-dependency-preparation` 联合复核，每端 15 条命令通过。
另以 `check_release_actions.py` 的工具来源、示例和版本管理核验函数对照该提交 Git 对象与下载的回执，
核对两份二进制、六份包内工具、引导脚本、五份示例输入、混合 PATH 与回退输出、每端三份版本列表。
限于 PR 候选，未对外发布或签发正式发行回执。

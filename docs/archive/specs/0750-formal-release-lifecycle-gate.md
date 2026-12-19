# SPEC-0750：正式 v1 发布回执要求双宿主版本管理证据

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：签发正式 v1 候选验收回执 · **唯一真源**：本片正式验收规则

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | 6 |
| 当前验收 | `5cb2db629e392bb2886f794bbc9abf2a135da45d`，接续 SPEC-0745 |
| 路线图 | [V6](../../roadmap/by-stage.md#p5-验收与发布) |
| 前置 Spec | [SPEC-0813](0813-actions-release-provenance.md)、[SPEC-0745](0745-preview-management-lifecycle-evidence.md) |

## 合同

[候选联合验收](../../development/preview-candidate.md#6-正式候选联合验收)同时启用完整双宿主能力和三项
Linux sanitizer 开关。在全部覆盖门通过后，Actions 核验还须取得两个宿主各两份版本管理状态的摘要。
旧管理步骤只有示例执行输出，缺少新回执时完整验收退出 1，stdout 为空。
真实内容仍有覆盖缺口时退出 3，保留原诊断。按历史或部分验收范围重读已有材料时保留原回执行为。

## 验收

- 当前父树在四项内容开关全部打开且模拟内容验收完成时，旧管理步骤错误签发了缺失生命周期摘要的回执。
  修订后旧步骤进入完整模式时拒绝，既有缺口仍按退出 3 报告，部分模式仍接受可认证的历史回执。
- 当前六项定向对照通过，包含现代双宿主摘要、checkout、指定下载包和步骤顺序。
- 沿用 [PR #512 的历史部分回执](https://github.com/Halckon/Koven/actions/runs/46348861809/attempts/1)，
  SHA-256 为 `166bc4f363d10709d266c941b82ec4ddc365c652cd52a5262bc6b413f22bb633`。
  当前正式同次双宿主发布证据待新 CI。

## 主干正式核验

[主干 CI 50457319380 attempt 1](https://github.com/Halckon/Koven/actions/runs/50457319380/attempts/1) 的 `c073a0695` 按四项内容开关完成[联合核验](../../specs/active/0567-v1-release-evidence.md#主干-c073a0695-联合核验)，返回 0。
原始 Actions 回执中的 `preview_management_sha256` 在 macOS 与 Linux 下分别包含
`managed.list.before.json`、`managed.list.after.json` 的完整 SHA-256，共四项。
本项验收覆盖版本管理证据门，未执行版本发布。

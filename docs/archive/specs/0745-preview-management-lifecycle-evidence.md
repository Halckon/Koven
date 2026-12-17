# SPEC-0745：Preview 本地版本管理生命周期证据

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 Preview 消费者的安装、激活和卸载 · **唯一真源**：本片的管理状态证据与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | 6 |
| 当前验收 | 联合候选 tree `5cb2db629e392bb2886f794bbc9abf2a135da45d`（未提交的本地候选树，无法直接检出；本账本随交付提交 [`86839206bf`](https://github.com/Halckon/Koven/commit/86839206bf6b16629a5d39d119d3bffa966ee109) 入库） |
| 路线图 | [V6](../../roadmap/by-stage.md#p5-验收与发布) |
| 前置 Spec | [SPEC-0805](../../specs/active/0805-preview-offline-verification.md)、[SPEC-0813](0813-actions-release-provenance.md) |

## 合同

macOS 和 Linux 各在独立 Preview consumer 作业中使用随包的版本管理入口。激活后首次 `list` 必须报告
唯一与候选提交和宿主 target 对应的已安装版本，`current` 指向该版本。停用并卸载后再次
`list` 必须报告空版本列表且无当前版本。脚本同时确认两个已清理的路径没有残留目录或符号链接。
各消费者把两个 `list` 的原始 JSON 与现有管理程序的 stdout、stderr 一同上传。

Actions 核验使用同一可信 run、attempt 和候选提交下两个成功的消费者作业。记录生命周期的新步骤
必须在两个宿主均成功。内容校验逐宿主核对候选 target、活动版本和卸载后的空状态，并在
`preview_management_sha256` 中记录各消费者的两个原始文件摘要。历史两宿主均成功执行旧管理步骤
时，按当时的回执重放；混用两种步骤、步骤缺失或跳过均失败。

## 验收

- 当前基点两个消费者都使用旧步骤且缺少两份状态输出。迁入后工作流 YAML 和两条管理脚本的 `bash -n` 通过。
  激活后与卸载后的 `list` 分别写入同一消费者证据目录，核对两处状态路径不存在后生成卸载回执。
- 核对两宿主原有 runner、触发条件、安装和上传定义。既有 Actions 定向对照覆盖旧与现代管理步骤、缺失与不一致的生命周期状态。
- 沿用 [PR #512 run 46348861809 attempt 1](https://github.com/Halckon/Koven/actions/runs/46348861809/attempts/1)
  的历史部分回执，SHA-256 `166bc4f363d10709d266c941b82ec4ddc365c652cd52a5262bc6b413f22bb633`。
  当前候选的正式双宿主安装与生命周期回执待新 CI。

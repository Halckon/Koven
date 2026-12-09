# SPEC-0766：Preview 安装的归档快照路径

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：维护 Preview 管理器的安装输入 · **唯一真源**：本片暂存路径及验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 6 |
| 原实现基点 | `38fe8c6777b50ef1fd0dc6169819e17f5f546e5b` 的 v1 合流候选 |
| 当前验收 | 联合候选 tree `9c124027283f89b0d5bc1a3dd6e274f7e8b892ab`（未提交的本地候选树，无法直接检出；本账本随交付提交 [`86839206bf`](https://github.com/Halckon/Koven/commit/86839206bf6b16629a5d39d119d3bffa966ee109) 入库） |
| 路线图 | [V6](../../roadmap/by-stage.md#p5-验收与发布) |
| 前置 Spec | [SPEC-0345](../../archive/specs/0345-preview-version-manager.md) |

## 合同

Preview 管理器仍使用归档快照及配对 checksum 做验证。内部归档目录保留用户输入的 basename，
让已有 checksum 文件名和 SHA-256 验证继续使用原值。校验副本、解包目录和归档快照各自占用独立路径。

## 验收

- `input.sha256` 和 `extracted` 两个文件名的回归在基点分别报验和不符和暂存目录已存在。
  修订后两种归档均通过同一套包校验和解包，完成安装、查询、激活、停用及卸载，并核对原始归档和
  checksum 的字节保持一致。
- 当前联合候选在迁入前复现两项失败。迁入后 macOS 的 Preview 管理、安装、打包协议共 67 项通过。
  协议夹具模拟宿主和编译器执行。
- 分别用 [PR #512 的两份原包](https://github.com/Halckon/Koven/actions/runs/46348861809/attempts/1) 的临时副本复核两种名称。
  四组均用原包内的 manifest 验证归档、暂存与解包；安装结果的编译器 SHA-256 与原包相同，原回执沿用。
  原包回放在 macOS 执行并替代宿主运行步骤，当前正式双宿主安装 CI 待验。

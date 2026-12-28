# SPEC-1434：按锁交付源码与严格离线复现

> **性质**：实施合同 · **状态**：done · **读取时机**：检查本项验收时 · **唯一真源**：本项交付与验收记录

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | `KOV-P6-1434` |
| 所属 Phase | Phase 6 |
| 语言规范 | [批准时 v0.101](../../archive/guides/v0.101/README.md)，[合流时 v0.103](../../guide/README.md)，无语言语义变化 |
| 批准依据 | 2026-12-27 用户要求推进 K02 评审、P06、D02 和 Registry，主干基点 `ce6924add` |
| 前置 Spec | [SPEC-1422](../../archive/specs/1422-locked-project-driver.md) |
| 关联 ADR | [ADR-0051](../../adr/accepted/0051-locked-source-projects.md) |

## 目标与边界

复用项目选根、锁图和 Git、Registry 校验。koven vendor 在新目录仅交付已锁定依赖，显式指定 KOVEN_HOME 消费。项目和本地 path 由使用方随源码带走，不传递访问配置。

## 验收

- [x] 在干净目录禁用传输，check、source-set、build --offline、test 可用，核对图、程序输出和锁。缺件、损坏、目标已存在均拒绝，不污染已有产物。
- [x] [PR #998 实现候选](https://github.com/Halckon/Koven/actions/runs/52132674572) `e0f6b376d` 的适用 CI、Code CI Evidence v2 和独立门禁通过。

## 本地验证

[离线进程测试](../../../crates/lang-cli/tests/package_driver_cli/vendor.rs)先复现缺少 `vendor` 命令。
macOS 上移走本地 Git 仓库和私有镜像后，按工作区成员导出。将项目、path 依赖、锁及交付目录复制到空目录，
删除原缓存，PATH 只保留汇编器和链接器。直接项目与工作区成员导出的图一致，搬移前后仅文件 URI 变化。
`check`、`build --offline` 和 `test` 通过，原生程序与测试均依次输出 `first` 和 `private`，锁字节不变。

未选版本、索引注释、额外缓存、凭据和镜像配置未进入交付目录。缺锁、过期选择器、缺包、内容篡改、
链接、已有目标及与源码或缓存重叠的输出均失败。纯 path 项目生成空目录，无需锁或工具主目录。
[发布竞争测试](../../../crates/lang-cli/src/package/mod.rs)确认暂存期间出现的空目标目录也不会被替换。

`cargo test --locked --offline -p lang-cli` 定向运行库单测以及 check_cli、koven_cli、package_driver_cli、
package_git、package_registry、project_cli、source_set_cli、test_cli、workspace_cli，共 286 项通过。
此轮通过 `--skip publication::` 排除另行验收的两项 Registry 发布测试。
库、koven 和 package_driver_cli 的定向 Clippy 以 `-D warnings` 通过。

独立审查后，先复现纯 path 输出污染缓存、占用锁路径和导出索引绕过写锁的三项回归。
统一输出检查后，7 项离线进程测试与 1 项索引并发单测通过。覆盖路径别名、未创建的嵌套测试根、
锁的暂存路径及镜像配置。库单测 33 项和 Registry 测试 15 项复跑通过。

复核补入大小写变体与反向软链接覆盖。采用已有逻辑根重叠判定，同一次导出复用已解析的目标。
合流后 package_driver_cli 全部 28 项通过，包含另行验收的 4 项发布测试。

## PR 复核

纯 path 闭包缺少依赖生产源码根时曾返回成功。复用生产发现后返回 2，不创建交付目录。
对尚未创建的路径，保留可移植的 ASCII 检查。非 ASCII 名称在目标卷的私有临时目录中比较，
不占用最终输出名。实测本机卷将 `Épreuves`、小写开头和组合重音形式视为相同目录，
修复前会写入测试根，修复后拒绝冲突并允许无关名称。合流后 package_driver_cli 30 项通过。

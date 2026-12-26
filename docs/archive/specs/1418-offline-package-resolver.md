# SPEC-1418：按构建根解析依赖和原子更新锁文件

> **性质**：实施合同 · **状态**：done · **读取时机**：核对本项范围和验收时 · **唯一真源**：本项交付与验收记录

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | `KOV-P6-1418` |
| 所属 Phase | Phase 6 项目工具库 |
| 语言规范 | [Guide v0.100](../../guide/README.md)，无语言语义变化 |
| 批准依据 | 2026-12-26 用户确认 K02 独立等价验证、P03、P04 和 G01，首批合流基点 `5ee6e43b6` |
| 前置 Spec | [SPEC-1413](1413-package-resolution-contract.md) |
| 关联 ADR | [ADR-0046](../../adr/accepted/0046-local-source-modules.md) |

## 目标与边界

为一个构建根从本地固定目录选择兼容实例，独立读写可复核的锁文件。

[解析器](../../../crates/lang-cli/src/package/resolve.rs)和[锁图](../../../crates/lang-cli/src/package/lock.rs)以精确 Git 及 Registry 约束为输入。复用项目名称与逻辑路径规则，与本地图共用分层排序。Git 选择器需先指定完整提交。暂不扩展 CLI。

## 验收

- [x] 拒绝环、同名异源、不同摘要、不可达节点与不兼容版本。冲突保留双方依赖链。定向更新保留无关版本，提交号不按字典序比较。失败保留旧锁。已锁定的兼容约束可只读复核。
- [x] [PR #994 实现候选](https://github.com/Halckon/Koven/actions/runs/51903510419) `d7258d5a6` 的双宿主 CI、Code CI Evidence v2、Kernel、F5 和 F6 通过。

## 本地验证

`cargo test --locked --offline -p lang-cli --test package_resolve` 14 项通过。原项目加载器单测 31 项、workspace_cli 4 项、source_set_cli 6 项及 koven_cli 4 项通过。复审复现并修复 Git 锁导致父版本降级和定向更新丢失冲突链。未读取远程服务。

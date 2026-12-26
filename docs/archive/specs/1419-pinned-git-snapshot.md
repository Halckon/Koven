# SPEC-1419：固定 Git 快照和可复用源码缓存

> **性质**：实施合同 · **状态**：done · **读取时机**：核对本项范围和验收时 · **唯一真源**：本项交付与验收记录

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | `KOV-P6-1419` |
| 所属 Phase | Phase 6 项目工具库 |
| 语言规范 | [Guide v0.100](../../guide/README.md)，无语言语义变化 |
| 批准依据 | 2026-12-26 用户确认 K02 独立等价验证、P03、P04 和 G01，首批合流基点 `5ee6e43b6` |
| 前置 Spec | [SPEC-1418](1418-offline-package-resolver.md) |
| 关联 ADR | [ADR-0046](../../adr/accepted/0046-local-source-modules.md) |

## 目标与边界

两个构建根可离线复用同一提交快照，并按真实路径将同仓源码库的依赖交给解析器。

[读取器](../../../crates/lang-cli/src/package/git_cache.rs)使用本地 Git 对象与既有项目清单读取规则。全树普通文件按逻辑路径排序、按块核验内容，完成前只写入私有目录。由调用者提供缓存目录、仓库和固定提交，不增加网络访问。

## 验收

- [x] 移动分支、替换引用与工作区改动不改变提交内容。缺对象、断流、并发、缓存篡改、越界、符号链接、子模块和大小写错误有独立对照。同仓子项目分别锁定，不把机器路径写入锁。
- [x] [PR #994 实现候选](https://github.com/Halckon/Koven/actions/runs/51903510419) `d7258d5a6` 的双宿主 CI、Code CI Evidence v2、Kernel、F5 和 F6 通过。

## 本地验证

`cargo test --locked --offline -p lang-cli --test package_git` 10 项通过。固定摘要向量、跨块二进制、竞争发布及真实本地 Git 到锁文件读回均已验证。仅本地普通库与裸库布局，测试使用普通库，未验证远端传输或关联工作树。

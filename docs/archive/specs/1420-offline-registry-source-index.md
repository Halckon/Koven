# SPEC-1420：源码包索引和发布身份离线核验

> **性质**：实施合同 · **状态**：done · **读取时机**：核对本项范围和验收时 · **唯一真源**：本项交付与验收记录

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | `KOV-P6-1420` |
| 所属 Phase | Phase 6 项目工具库 |
| 语言规范 | [Guide v0.100](../../guide/README.md)，无语言语义变化 |
| 批准依据 | 2026-12-26 用户确认 K02 独立等价验证、P03、P04 和 G01，首批合流基点 `5ee6e43b6` |
| 前置 Spec | [SPEC-1418](1418-offline-package-resolver.md) |
| 关联 ADR | [ADR-0046](../../adr/accepted/0046-local-source-modules.md) |

## 目标与边界

在固定索引和源码 tar 之间验证发布身份，输出可交给同一解析器的条目。

[索引与归档](../../../crates/lang-cli/src/package/registry.rs)按[源码包协议](../../architecture/project-driver.md)绑定 HTTPS 来源、精确版本、语言版本、摘要、下载位置、依赖约束与撤回标记。下载字节由调用方提供，不解包，不创建网站或服务。

## 验收

- [x] 同一身份除撤回标记外不可改写。普通 tar 的清单、路径、所有生产根和依赖边与索引相符。禁止路径依赖、跨源替换和未声明字段。首次解析不得选择撤回版本。
- [x] [PR #994 实现候选](https://github.com/Halckon/Koven/actions/runs/51903510419) `d7258d5a6` 的双宿主 CI、Code CI Evidence v2、Kernel、F5 和 F6 通过。

## 本地验证

`cargo test --locked --offline -p lang-cli --test package_registry` 6 项通过。独立固定摘要、畸形归档、清单错配与撤回联验通过。复审补充缺少第二源码根、生产根与测试根冲突、嵌套根及允许省略未使用测试目录的验证。未上线私有或公共 Registry。

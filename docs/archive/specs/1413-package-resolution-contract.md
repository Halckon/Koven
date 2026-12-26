# SPEC-1413：源码包身份与独立锁定合同

> **性质**：实施合同 · **状态**：done · **读取时机**：核对本项范围和验收时 · **唯一真源**：本项交付与验收记录

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | `KOV-P6-1413` |
| 所属 Phase | Phase 6 工具链 |
| 语言规范 | [Guide v0.100](../../guide/README.md)，无语言语义变化 |
| 批准依据 | 2026-12-26 用户批准六组首批并行开发，基于 `69654e12d` |
| 前置 Spec | [SPEC-0957](../../archive/specs/0957-workspace-local-modules.md) |
| 关联 ADR | [ADR-0046](../../adr/accepted/0046-local-source-modules.md) |

## 目标与边界

为 Git、Registry 和本地路径给出共用的包身份、依赖边与离线读取边界。

[候选合同](../../proposals/package-resolution.md)定义按构建根独立锁定、共用缓存、单版本限制与未来类型隔离。承接 P01。保留现有 path 读取规则，暂不启用远程字段。

保留现行项目语义和安装边界，不改 E2/E3、E5、通用 C ABI 或 Registry 服务。

## 验收

- [x] 用根项目、传递库、菱形和两个独立应用说明正确解析与冲突。明确读写边界、缓存缺失和来源不一致时的行为。
- [x] [PR #994 实现候选](https://github.com/Halckon/Koven/actions/runs/51903510419) `d7258d5a6` 的双宿主 CI、Code CI Evidence v2、Kernel、F5 和 F6 通过。

## 本地验证

Python tomllib 解析两段 TOML，核对根、节点编号、依赖名称、边、分支、同提交不同子目录。现行 `kovenc check --project` 拒绝示例远程字段并退出 2。菱形、版本冲突和缓存为后续实现的验收向量，未执行远程解析。

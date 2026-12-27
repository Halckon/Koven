# SPEC-1423：私有 Registry 按锁获取与缓存复核

> **性质**：实施合同 · **状态**：done · **读取时机**：核对本项范围和验收时 · **唯一真源**：本项交付与验收记录

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | `KOV-P6-1423` |
| 所属 Phase | Phase 6 |
| 语言规范 | [批准时 v0.100](../guides/v0.100/README.md)，[合流时 v0.101](../../guide/README.md)，无语言语义变化 |
| 批准依据 | 2026-12-26 用户确认在 #994 合并后推进 K02 缺失证据、P05 与 Registry，基点 `fd1f24972` |
| 前置 Spec | [SPEC-1420](../../archive/specs/1420-offline-registry-source-index.md) |
| 关联 ADR | [ADR-0051](../../adr/accepted/0051-locked-source-projects.md) |

## 目标与边界

以 G01 的索引和 tar 格式接入显式私有来源，复用 P05 解析与加载流程。校验精确来源、发布身份、撤回状态、归档与目录内容。无发布服务或公共源回退。

## 验收

- [x] 示例库从 Git 切到指定 Registry，源码 import 保持不变，显式改锁后离线重建。缺包、拒绝访问、篡改、跨源或不完整输入不得覆盖旧锁。
- [x] [PR #996 实现候选](https://github.com/Halckon/Koven/actions/runs/52034351435) `75c9a096f` 通过双宿主 CI、Code CI Evidence v2 和独立门禁。

## 本地验证

- [项目入口用例](../../../crates/lang-cli/tests/package_driver_cli.rs) `explicit_git_to_private_migration_reuses_imports_and_offline_build` 通过。缺少镜像或传递依赖时原锁字节不变。显式更新后清空缓存，仅篡改同源传递依赖 `codec` 的摘要。首次 `fetch` 失败并保留锁，恢复索引后直接重试成功。移走镜像、Git 仓库与来源配置后，离线构建运行输出 `private`。
- `cargo test --locked --offline -p lang-cli --test package_registry --test package_driver_cli --no-fail-fast` 通过。[注册源用例](../../../crates/lang-cli/tests/package_registry.rs) 15 项、项目入口 11 项。索引读取与发布共用目录锁后，四个写入者并发冷取用例另连续通过 256 次。
- 本机以 `report` 依赖 `codec 1.2.0` 的旧锁复验 `koven resolve`。改发布摘要、换下载源、改直接边、删除发布、损坏 tar、拒绝访问均退出 2，旧锁字节不变，未留临时锁。随后移除镜像配置，热缓存 `check` 通过。
- 传输验证使用本地镜像和受控 `curl` 进程替身，覆盖请求地址、重定向和访问失败。未联调真实 HTTPS 服务、证书或认证。

## 主干合流复核

`3e023b3da` 本机以临时 CA、系统 curl 及回环 TLS 1.3 服务补验。未信任证书、403 与 302 均被拒绝。首次解析取索引与两个源码包。清空缓存后只读检查未发请求。按锁获取时 `codec` 返回 401，恢复后重试只请求 `codec.tar`。热构建未联网，停服后 `check`、`source-set --graph`、`build --offline` 通过，两次运行输出 `verified`，锁字节未变。只给测试进程指定 CA，未联调真实私有服务的登录或授权。

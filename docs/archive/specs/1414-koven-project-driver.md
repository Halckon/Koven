# SPEC-1414：独立项目工具复用同套编译器

> **性质**：实施合同 · **状态**：done · **读取时机**：核对本项范围和验收时 · **唯一真源**：本项交付与验收记录

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | `KOV-P6-1414` |
| 所属 Phase | Phase 6 工具链 |
| 语言规范 | [Guide v0.100](../../guide/README.md)，无语言语义变化 |
| 批准依据 | 2026-12-26 用户批准六组首批并行开发，基于 `69654e12d` |
| 前置 Spec | [SPEC-0957](../../archive/specs/0957-workspace-local-modules.md) |
| 关联 ADR | [ADR-0046](../../adr/accepted/0046-local-source-modules.md) |

## 目标与边界

为本地项目提供独立 koven 进程入口，保持已有 kovenc 调用和输出协议。

[项目驱动](../../../crates/lang-cli/src/koven.rs)与编译器同包，复用同目录编译器的项目加载、工作区选择和原生执行。原 Cargo 默认入口保留。暂不引入下载、解锁或另一套命令语法。

保留现行项目语义和安装边界，不改 E2/E3、E5、通用 C ABI 或 Registry 服务。

## 验收

- [x] [进程测试](../../../crates/lang-cli/tests/koven_cli.rs)核对源码图、运行、错误码和缺少配套编译器时拒绝 PATH 回退。驱动被重复安装为编译器时不能无限重启。
- [x] [PR #994 实现候选](https://github.com/Halckon/Koven/actions/runs/51903510419) `d7258d5a6` 的双宿主 CI、Code CI Evidence v2、Kernel、F5 和 F6 通过。

## 本地验证

`cargo build --locked --offline -p lang-cli` 和 `cargo test -p lang-cli --bin koven --test koven_cli` 通过，1 个单测、4 个进程用例。check_cli、project_cli、source_set_cli、test_cli、workspace_cli 合计 196 项通过。另在本机逐一构建运行 report、audit，核对两入口输出、图、JSON 错误以及复制和链接回指退出 2。未测试真实打包。

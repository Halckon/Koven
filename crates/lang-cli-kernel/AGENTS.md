# AGENTS.md — lang-cli-kernel

本 crate 为 `lang-cli` 的零第三方依赖、零 LLVM、纯算法共享内核，供生产 CLI 与 F6 双轨证明共用；不承载 I/O、进程启动或终端渲染。

## 按任务读取

| 修改内容 | 必读文档 |
|---|---|
| crate 边界与依赖 | [流水线与 Workspace](../../docs/architecture/pipeline-and-workspace.md)、[ADR-0042](../../docs/adr/accepted/0042-lang-cli-kernel-workspace-member.md) |
| CLI 纯内核契约 | [SPEC-0583](../../docs/specs/active/0583-f6-cli-args-machine-proof.md)、[工具架构](../../docs/architecture/tooling.md) |

## 边界与验证

- 保持零第三方依赖、零 LLVM 依赖、零内部 workspace 依赖与 `#![forbid(unsafe_code)]`，禁止引入文件/进程/环境变量副作用。
- 修改内核后至少运行 `cargo test --locked --offline -p lang-cli-kernel`、`cargo clippy --locked --offline -p lang-cli-kernel --all-targets -- -D warnings` 与对应的 `lang-cli` 下游测试。

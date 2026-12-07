# `lang-codegen-kernel` 领域规则

> **性质**：Scoped 工作规则 · **状态**：current · **读取时机**：修改 `crates/lang-codegen-kernel/` 或其 `lang-codegen` 接线边界时 · **唯一真源**：依赖边界以 [ADR-0043](../../docs/adr/accepted/0043-lang-codegen-kernel-workspace-member.md) 为准

## 按任务读取

- **新增或修改纯算法内核**：[ADR-0043](../../docs/adr/accepted/0043-lang-codegen-kernel-workspace-member.md)、[流水线与 Workspace](../../docs/architecture/pipeline-and-workspace.md)
- **F6 交付与范围**：[Specs 索引](../../docs/specs/README.md)、[Active Specs](../../docs/specs/active/README.md)

## 硬边界

1. 零第三方 Cargo 依赖、零 LLVM 依赖、零内部 workspace 依赖；保持 `#![forbid(unsafe_code)]`。
2. 仅承载无 I/O、无 LLVM IR 发射的纯 SSA / ABI / 所有权与布局算法内核，不改变外部语义。

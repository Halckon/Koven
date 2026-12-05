# ADR-0042: 新增 `lang-cli-kernel` 零 LLVM 纯内核 Workspace Member

> **性质**：架构决策记录 · **状态**：accepted · **读取时机**：变更 workspace member、CLI 纯内核边界或 F6 轨道 C 验证范围时 · **唯一真源**：本 ADR 的边界与依赖合同

## 状态

accepted

## 接受依据

2026-12-02 用户明确选择批准新增 `lang-cli-kernel` 作为独立 workspace member，并补齐 ADR 与工作区依赖护栏更新（针对 PR #608 / #609 架构门禁）；局部扩展 [ADR-0002](0002-bootstrap-workspace-layout.md)。

## 背景

[ADR-0002](0002-bootstrap-workspace-layout.md) 在 Phase 0 确立了五个 Cargo workspace member，`lang-cli` 同时依赖 `lang-frontend` 与 `lang-codegen`。由于 `lang-codegen` 绑定 LLVM 21.1（`inkwell`），轻量 F6 Kani CI 无法在不安装完整 LLVM 工具链的前提下直接验证 `lang-cli` 内的纯算法逻辑（CLI 参数解析、诊断转义、运行控制、manifest 校验、`format`/`check` 参数规划等）。

## 决策

- 新增第六个 workspace member `crates/lang-cli-kernel/`（library crate），使根 workspace 固定包含 `lang-frontend`、`lang-codegen`、`lang-cli`、`lang-cli-kernel`、`lang-lsp`、`lang-std` 六个 member。
- 严格依赖边界（保持单向无环）：
  - `lang-cli-kernel` 保持零第三方 Cargo 依赖、零 LLVM 依赖、零内部 workspace 依赖，且 crate 级强制 `#![forbid(unsafe_code)]`；
  - 仅允许 `lang-cli` 直接依赖 `lang-cli-kernel`（允许内部直接依赖边共五条，不含反向边）；
  - `lang-cli-kernel` 只承载无 I/O、无 LLVM、无诊断渲染全局副作用的纯算法内核，外部 CLI 行为、协议与退出码仍由 `lang-cli` 统一负责并保持不变。
- 同步更新 `scripts/check_workspace_dependencies.py` 与 `scripts/check_docs.py` 的成员与 ADR 清单门禁，禁止未经独立 ADR 新增其他 member 或依赖边。

## 替代方案

### 方案 A：将纯内核保留在 `crates/lang-cli` 内部模块

拒绝。`lang-cli` 直接依赖 `lang-codegen` / `inkwell`，会导致 Kani 在无 LLVM 的 F6 轻量 CI 环境中无法编译 `lang-cli` 验证目标；若靠条件编译剥离 `lang-codegen`，则会引入与生产不一致的构建配置与维护分叉。

### 方案 B：将 `lang-cli-kernel` 作为非 workspace member 的独立 path crate

拒绝。`scripts/check_workspace_dependencies.py` 拒绝 workspace member 依赖非 member path crate，且游离 crate 无法享受根 workspace 的版本、edition、MSRV 与统一 lint/fmt/clippy 管控。

## 后果

收益：

- `lang-cli` 纯算法内核可在零 LLVM 环境下直接运行 `cargo test` 与 `cargo kani -p lang-cli-kernel --lib`，保持生产源码与 F6 双轨证明的直接对应；
- `lang-cli` 生产路径复用单一实现，不产生双份逻辑或特性门控分叉。

代价与风险：

- workspace 成员数由 5 增至 6，所有 workspace 边界文档与依赖门禁需同步维护；必须持续约束 `lang-cli-kernel` 不引入第三方依赖、LLVM 依赖或非纯逻辑。

## 关联

- 相关 Spec：[SPEC-0583](../../archive/specs/0583-f6-cli-args-machine-proof.md)、[SPEC-0584](../../archive/specs/0584-f6-cli-diagnostic-escape-machine-proof.md)、[SPEC-0585](../../archive/specs/0585-f6-cli-run-control-machine-proof.md)、[SPEC-0586](../../archive/specs/0586-f6-cli-project-manifest-machine-proof.md)、[SPEC-0587](../../archive/specs/0587-f6-cli-format-args-machine-proof.md)、[SPEC-0588](../../archive/specs/0588-f6-cli-check-args-machine-proof.md)
- 局部扩展的 ADR：[ADR-0002](0002-bootstrap-workspace-layout.md)
- 取代的 ADR：无
- 被以下 ADR 取代：无

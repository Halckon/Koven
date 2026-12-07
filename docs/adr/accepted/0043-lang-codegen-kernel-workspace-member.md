# ADR-0043: 新增 `lang-codegen-kernel` 零 LLVM 纯内核 Workspace Member

> **性质**：架构决策记录 · **状态**：accepted · **读取时机**：变更 workspace member、Codegen 纯内核边界或 F6 轨道 D 验证范围时 · **唯一真源**：本 ADR 的边界与依赖合同

## 状态

accepted

## 接受依据

2026-12-05 用户明确批准启动轨道 D（`lang-codegen` 形式化验证），沿用 [ADR-0042](0042-lang-cli-kernel-workspace-member.md) 的零 LLVM 纯内核拆分模式，局部扩展 [ADR-0002](0002-bootstrap-workspace-layout.md)。

## 背景

[ADR-0002](0002-bootstrap-workspace-layout.md) 与 [ADR-0042](0042-lang-cli-kernel-workspace-member.md) 确立了六个 Cargo workspace member，`lang-codegen` 直接绑定 LLVM 21.1（`inkwell`）。轻量 F6 Kani CI 无法在不安装完整 LLVM 工具链的前提下直接验证 `lang-codegen` 内的纯算法内核（如 ADR-0033 inline nullable niche 判定、SSA 所有权半格折叠、边界 ABI 角色校验等）。

## 决策

- 新增第七个 workspace member `crates/lang-codegen-kernel/`（library crate），使根 workspace 固定包含 `lang-frontend`、`lang-codegen`、`lang-codegen-kernel`、`lang-cli`、`lang-cli-kernel`、`lang-lsp`、`lang-std` 七个 member。
- 严格依赖边界（保持单向无环）：
  - `lang-codegen-kernel` 保持零第三方 Cargo 依赖、零 LLVM 依赖、零内部 workspace 依赖，且 crate 级强制 `#![forbid(unsafe_code)]`；
  - 仅允许 `lang-codegen` 直接依赖 `lang-codegen-kernel`（允许内部直接依赖边共六条，不含反向边）；
  - `lang-codegen-kernel` 只承载无 I/O、无 LLVM IR 发射的纯算法内核，外部 SSA、ABI 与 Codegen 行为保持不变。
- 同步更新 `scripts/check_workspace_dependencies.py` 与 `scripts/check_docs.py` 的成员与 ADR 清单门禁，禁止未经独立 ADR 新增其他 member 或依赖边。

## 替代方案

### 方案 A：将纯内核保留在 `crates/lang-codegen` 内部模块

拒绝。`lang-codegen` 直接依赖 `inkwell`，会导致 Kani 在无 LLVM 的 F6 轻量 CI 环境中无法编译 `lang-codegen` 验证目标。

### 方案 B：将 `lang-codegen-kernel` 作为非 workspace member 的独立 path crate

拒绝。`scripts/check_workspace_dependencies.py` 拒绝 workspace member 依赖非 member path crate，且游离 crate 无法享受根 workspace 的版本、edition、MSRV 与统一 lint/fmt/clippy 管控。

## 后果

收益：

- `lang-codegen` 纯算法内核可在零 LLVM 环境下直接运行 `cargo test`、`cargo clippy` 与 `cargo kani -p lang-codegen-kernel --lib`，保持生产源码与 F6 双轨证明的直接对应；
- `lang-codegen` 生产路径复用单一实现，不产生双份逻辑或特性门控分叉。

代价与风险：

- workspace 成员数由 6 增至 7，所有 workspace 边界文档与依赖门禁需同步维护；必须持续约束 `lang-codegen-kernel` 不引入第三方依赖、LLVM 依赖或非纯逻辑。

## 关联

- 相关 Spec：[SPEC-0634](../../archive/specs/0634-f6-codegen-inline-nullable-machine-proof.md)、[SPEC-0635](../../archive/specs/0635-f6-codegen-type-ownership-machine-proof.md)、[SPEC-0636](../../archive/specs/0636-f6-codegen-call-abi-machine-proof.md)
- 局部扩展的 ADR：[ADR-0002](0002-bootstrap-workspace-layout.md)、[ADR-0042](0042-lang-cli-kernel-workspace-member.md)
- 取代的 ADR：无
- 被以下 ADR 取代：无

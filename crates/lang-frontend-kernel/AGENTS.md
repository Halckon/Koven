# `lang-frontend-kernel` 领域规则

> **性质**：Scoped 工作规则 · **状态**：current · **读取时机**：修改 `crates/lang-frontend-kernel/` 或其 `lang-frontend` 投影边界时 · **唯一真源**：依赖边界以 [ADR-0046](../../docs/adr/accepted/0046-lang-frontend-kernel-ownership-shadow.md) 为准

## 按任务读取

- **修改判定或中立输入**：[ADR-0046](../../docs/adr/accepted/0046-lang-frontend-kernel-ownership-shadow.md)、[所有权架构](../../docs/architecture/ownership.md)、[所有权](../../docs/guide/10-ownership-borrowing-drop.md)
- **影子接入交付**：[SPEC-0944](../../docs/specs/active/0944-ownership-kernel-shadow.md)

## 硬边界

1. 零第三方 Cargo 依赖、零内部 workspace 依赖、无 I/O；保持 `#![forbid(unsafe_code)]`。
2. 只承载所有权、借用、清理与返回来源的纯判定；输入只是中立的 `input::Input`，不读取 AST 或前端类型。
3. 判定变化须经 `scripts/loan_kernel/phase2_replay` 的语料对照证明不引入与前端的新分歧；差分语料与 Python 参考演算的测试留在 `scripts/loan_kernel/rust`。
4. 影子模式下内核结果不改变任何诊断或阶段产物；改变这一点须另立 ADR 或 Spec。

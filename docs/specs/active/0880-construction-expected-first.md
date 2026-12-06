# SPEC-0880：constructor 类型实参先读 expected type

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护 constructor/case/Box 的类型实参推导顺序 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2 |
| 语言规范 | [Guide 11 类型实参与受控 Expected-Result 推导](../../guide/11-copyability-layout-construction.md#类型实参与受控-expected-result-推导) |
| 启用账本 | [v0.57](../../archive/migrations/v0.57-enablement.md) |

v0.56 的 Guide 11 规定先由 operand 推导、仅在仍有未决参数时读取 expected type。前端 construction
检查自 2026-08 起一直先采用独立、完整的同 root expected type（可空取非空内层），再以替换后的参数
类型检查 operand；Kotlin 同样如此。用户裁定按最佳实践调整 Guide，本片只修订规范、测试期望与回归测试，
不改变编译器行为。

## 非目标

不改变泛型 callable 的单向推导；不引入 common type、widening 或型变；不改 L0084 的类型名渲染。

## 验收

- `val wide: Holder<Long> = Holder(1)`、返回位置与可空 expected type 在双入口运行。
- expected type 与 operand 冲突时 L0084 落在 operand；无 expected type 时冲突 operand 为 L0144。
- `multifile_type_capability_graph::inferred_partial_constructor_still_checks_known_capability_failure`
  的 `val constrained: Needs<Int> = Needs(value)` 期望由 L0115 改为 operand 上的 L0084，final admission
  中对应根由 L0165 变为 L0084。

### 本地回执

2026-12-06，macOS arm64：上述 frontend 测试 10/10、`native_cli construction_expected` 2/2 通过。
因行为不变，新增回归测试在修订前同样通过，不构成失败先行；该测试此前在 main、0856 与合流分支上同样失败。

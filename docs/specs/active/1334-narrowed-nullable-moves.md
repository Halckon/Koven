# SPEC-1334：窄化后的可空值捕获与按值消费

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：实现或核对本项规则时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-E5-1334` |
| 所属 Phase | Phase 3–5 |
| 语言规范 | 现行 [Guide v0.100](../../guide/README.md)，[Guide 09](../../guide/09-nullability-errors.md)、[Guide 07](../../guide/07-calls-lambdas-closures.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md) |
| 批准依据 | 用户的 E5 持续修复目标；SPEC-1330 §4 登记的 T4、O6、R4 遗留 |
| 前置 Spec | [SPEC-1330](1330-e5-second-layered-review.md) |
| 前置 ADR | 无 |
| 关联 ADR | 无 |
| 阻塞项 | 无 |
| 影响范围 | `lang-frontend`（类型、所有权）、`lang-codegen` |
| 语言语义变更 | 否，补齐既有规则的原生构建 |

## 1. Goal

Guide 已允许、check 已通过的窄化后用法能够构建并正确运行。

## 2. 背景

SPEC-1330 复审发现这些程序 check 通过而构建报 MissingFact 或 UnsupportedNode。

## 3. 范围与需求

- N1：lambda 捕获已收窄为非空的形参或局部值，按收窄后的类型读取。
- N2：窄化后的可空 class 按值消费，如 `if (o != null) eat(o)`；含带 `deinit` 的 `if (o == null) { return … }; return o`。
- N3：借用枚举载荷的 `.size`，以及 `5 in w`（`w` 为借用的 View）。
- 每条路径上资源恰好析构一次；做不到的形状保持明确诊断并在此登记。

## 4. 非目标

- 不改变窄化失效规则、捕获规则或 Guide 条文。

## 5. 验收标准

- [ ] N1–N3 各有双入口原生用例，修前失败
- [ ] 析构次数与提前退出有可观察断言，macOS `leaks` 为 0
- [ ] 窄化被写入或移动破坏后仍报原诊断

## 6. 实施计划

1. [ ] 复现并写失败测试 → 验证：错误码与登记一致
2. [ ] 逐项最小修复 → 验证：定向测试

## 7. 验证记录

| 验收项 / 命令 | 结果 | 未运行原因 |
|---|---|---|
| 全部 | 未执行 | 实施中 |

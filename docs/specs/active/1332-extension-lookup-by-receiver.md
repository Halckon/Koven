# SPEC-1332：扩展查找按 receiver 筛选

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：实现或核对本项规则时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-GUIDE-1332` |
| 所属 Phase | Phase 2 |
| 语言规范 | 现行 [Guide v0.100](../../guide/README.md)，[Guide 02](../../guide/02-names-files-packages.md)、[Guide 05](../../guide/05-declarations-callables.md#可信扩展声明) |
| 批准依据 | 2026-12-24 用户对三项裁定建议答复「3个问题都按建议来」 |
| 前置 Spec | [SPEC-1330](1330-e5-second-layered-review.md) |
| 前置 ADR | 无 |
| 关联 ADR | 无 |
| 阻塞项 | 无 |
| 影响范围 | `lang-frontend`（名称解析、类型检查）、`lang-lsp` |
| 语言语义变更 | 是，随 Guide v0.100 启用 |

## 1. Goal

`receiver.name` 能找到 receiver 匹配的可见扩展，与同名局部、参数、顶层函数及其他 package 的扩展无关。

## 2. 背景

此前 `val trim = a.trim()` 之后再写 `a.trim()` 报 L0080；同时通配导入两个标准 package 时 `xs.contains(3)` 被判歧义。

## 3. 范围与需求

- 成员仍优先；没有同名成员时，按成员名收集全部可见扩展，再按 receiver 类型筛选。
- 同名 local、参数、非扩展顶层函数不参与也不遮蔽。
- 筛选后仍有 exact import 来源时，不考虑 wildcard 来源；其余按既有 overload 规则。
- 扩展函数与扩展属性、普通调用与 `?.` 调用同规则。
- 更新按旧读法编写的断言，逐条在本 Spec 记录。

## 4. 非目标

- 不改变普通名称查询、两个 exact import 的同名冲突，不开放用户扩展声明。

## 5. 验收标准

- [ ] 正例：局部、参数、顶层函数同名；两个及以上 wildcard 同名扩展；扩展属性；`?.`；lambda 内外
- [ ] 反例：未 import 的扩展仍不可见；同名普通值直接调用仍按局部解析；receiver 全不匹配时的诊断不变
- [ ] 双入口原生运行；LSP 跳转与补全指向正确扩展
- [ ] 旧断言改动逐条列出

## 6. 实施计划

1. [ ] 先写失败测试 → 验证：旧实现失败
2. [ ] 收集与筛选改到 receiver 已知之后 → 验证：名称、类型与标准库扩展定向测试

## 7. 验证记录

| 验收项 / 命令 | 结果 | 未运行原因 |
|---|---|---|
| 全部 | 未执行 | 实施中 |

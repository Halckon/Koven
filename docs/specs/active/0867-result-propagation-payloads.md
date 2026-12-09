# SPEC-0867：Result 后缀传播的标量和拥有型枚举错误

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：核对 Result 后缀传播的原始载荷 · **唯一真源**：本片载荷范围及验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 基点 | `7af9d2a828535a4f8a2a589b580b6a7d88ea18a1`，首轮候选 tree `21fa144d238127075dfcd5c505afff6da6e9b96f`（未提交的本地候选树，无法直接检出；本账本随交付提交 [`45168d116c`](https://github.com/Halckon/Koven/commit/45168d116c946173f0298fb7a85c1c28bec4a5f2) 入库） |
| 路线图 | [N08](../../roadmap/by-stage.md#p2-补齐现有-guide-能力) |
| 所属 Phase | Phase 2、3、4 |
| 前置 Spec | [0858 Unit 结果载荷](0858-unit-result-carrier.md)、[0862 Result 原生传播](0862-result-propagation-native.md) |
| 语言规范 | [Guide 09](../../guide/09-nullability-errors.md#resultt-e-与-postfix-) |

## 交付范围

内建 Result 的 `?` 承接八种整数、Boolean、Char、Float、Double、String 和 Unit。
错误载荷可用已具复制能力结论且能通过既有原生布局门禁的非泛型枚举，包括含拥有型字段的枚举。
operand 与 enclosing return 仍须为内建 Result，且错误类型精确相同。

正常与失败边沿用 [SPEC-0862](0862-result-propagation-native.md) 的活动标签、载体消费和提前退出清理。
当选中字段为零尺寸 Unit 时，MoveOnly 载体仍先拆解消费，再产生 Unit SSA 值；Copyable 载体可直接形成 Unit。

## 验收

- 既有 macOS 验收使用单文件和项目入口，覆盖 `parseLong` 的最大 Long 与 InvalidDigit 偏移、12 种标量、跨载体 MoveOnly 错误及
  零尺寸 Unit。MoveOnly 错误测试在调用者的析构中观察原行号和含 UTF-8 / NUL 的字符串。
  标量与枚举编译器 SHA-256 为 `b8c7cf1891d79673201e27705e15e562ab14b4f9fa5338f874ee467ef87b8d72`，
  Unit 编译器为 `70d32b2133847473df082330fb2eb200beb95651ecf0d662cdf4f59e6e6670c1`。本次移植复用原四项回归源码。
- 初次迁移在 `Char`、`Float`、`Double` 及含 Char 的 Unit 组合上遇到 Refine 的 Copyable 枚举载荷边界。
  复用现有定长标量布局判定后，macOS arm64 和固定 Linux x86_64 各通过五项原生 CLI 测试，
  包括十二种标量、两个 Unit 载荷位置、`parseLong` 和拥有型枚举错误。
- `text_log_summary` 的 Unit 表达式修正沿用 [SPEC-0732](0732-result-entry-oracle-unit.md)。
  修正版经两宿主的单文件和项目均通过 `check`，首次原生拒绝推进到 MoveOnly 枚举结果入口。
  正式双宿主候选 CI 待验。

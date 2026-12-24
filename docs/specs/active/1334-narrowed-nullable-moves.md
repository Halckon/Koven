# SPEC-1334：窄化后的可空值捕获与按值消费

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：实现或核对本项规则时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-E5-1334` |
| 所属 Phase | Phase 3–5 |
| 语言规范 | 现行 [Guide v0.100](../../guide/README.md)，[Guide 09](../../guide/09-nullability-errors.md)、[Guide 07](../../guide/07-calls-lambdas-closures.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md) |
| 批准依据 | 用户的 E5 持续修复目标；SPEC-1330 §4 登记的 T4、O6、R4 遗留 |
| 前置 Spec | [SPEC-1330](../../archive/specs/1330-e5-second-layered-review.md) |
| 前置 ADR | 无 |
| 关联 ADR | 无 |
| 阻塞项 | 无 |
| 影响范围 | `lang-frontend`（类型、所有权）、`lang-codegen` |
| 语言语义变更 | 否，补齐既有规则的原生构建 |

## 1. Goal

Guide 已允许、check 已通过的窄化后用法能够构建并正确运行。

## 2. 背景

SPEC-1330 复审发现这些程序在构建时报 MissingFact 或 UnsupportedNode；其中带 `deinit` 的 `if (o != null) eat(o)` 在 check 阶段就报延后交付。

## 3. 范围与需求

- N1：lambda 捕获已收窄为非空的形参或局部值，按收窄后的类型读取。
- N2：窄化后的可空 class 按值消费，如 `if (o != null) eat(o)`；含带 `deinit` 的 `if (o == null) { return … }; return o`。
- N3：借用枚举载荷的 `.size`，以及 `5 in w`（`w` 为 `borrow val` 形成的 View；View 形参原本就可用）。
- 每条路径上资源恰好析构一次；做不到的形状保持明确诊断并在此登记。

## 4. 非目标

- 不改变窄化失效规则、捕获规则或 Guide 条文。

### 未支持形状

| 形状 | 诊断 |
|---|---|
| 收窄后的资源 class 绑定到新局部、作构造实参、调用 `own` 方法 | check 通过，构建报 UnsupportedNode（此前 check 即报延后交付） |
| `o == null \|\| o.n == 3` 提前返回后再消费 | UnsupportedNode |
| `&&` 组合、嵌套条件消费后不退出、`var` 绑定 | 延后交付 |
| 可空 List 按值消费；捕获收窄后的 List | UnsupportedNode |

复现中另见的既有限制，与窄化无关，本片未改：`own r: R` 的 String 字段直接用于 `println` 或插值；嵌套 lambda 捕获外层局部；
不同分支返回不同闭包、直接调用返回的临时闭包；对借用枚举形参写 `if (e is E.A)`；泛型资源 class 按值传参；`in` 作用于字段或载荷中的 Map。

旧断言改动：v1 合流分支的 `early_return_narrowed_local_field_stays_unsupported` 要求提前返回收窄后的字段插值保持不支持；
本片放开该收窄后它可以正确构建，改为 `early_return_narrowed_owner_lends_its_string_field`，断言输出与析构次数。

## 5. 验收标准

- [x] N1–N3 各有双入口原生用例，修前失败
- [x] 析构次数与提前退出有可观察断言，macOS `leaks` 为 0
- [x] 窄化被写入或移动破坏后仍报原诊断

## 6. 实施计划

1. [x] 复现并写失败测试 → 验证：错误码与登记一致
2. [x] 逐项最小修复 → 验证：定向测试

## 7. 验证记录

| 验收项 / 命令 | 结果 | 未运行原因 |
|---|---|---|
| 修前证据 | 三个正例程序的初版在基线上均构建失败 | N3 终版未整体在基线重跑，其中 List `.size` 与 `5 in w` 单独确认失败 |
| `conditional_ownership_cli`（含两入口与 macOS `leaks`） | 13 通过，0 失败 | Linux 未在本地运行 |
| 前端：8 个所有权、类型目标；`--lib drop_planner` | 222 通过；536 通过、2 忽略 | 其余由 PR 的 CI 覆盖 |
| 中后端定向；`native_cli` 定向；三个借用与 View 目标 | 660、415、56 通过，0 失败 | 同上 |
| 三个 crate 的 clippy、fmt、文档门禁 | 通过 | — |
| 独立复核 | 主代理逐行复核；空值分支释放只在直接判空且绑定不可改写时生效 | — |

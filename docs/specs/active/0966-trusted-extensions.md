# SPEC-0966：可信扩展声明统一基底

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护扩展声明准入、扩展调用查找、N1a/String 扩展绑定或 L0176 时 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2（扩展声明准入、查找与选择）；4/5 复用既有调用 lowering |
| 语言规范 | [Guide 05 可信扩展声明](../../guide/05-declarations-callables.md#可信扩展声明)（v0.85，[启用账本](../../archive/migrations/v0.85-enablement.md)） |
| 路线图 | L6b、S3、L16 的共同前置（[提案 §3.1](../../proposals/v1-undefined-surfaces.md#31-可信扩展声明的统一基底l6bs3l16-共同前置)） |
| 前置 | [SPEC-0886](0886-text-queries.md) String 扩展白名单；N1a 范围扩展 |

## 背景

v0.84 前，显式 receiver 只有两张封闭白名单：String Borrow 扩展按函数名与精确签名逐个登记
（`BoundTextExtensionKind`），N1a 范围扩展只认产出 `View` 的 List/View receiver。后续 math、集合算法
与高层 API 都需要新的 receiver 和普通值结果；继续逐个加名字就是按算法名加 intrinsic。

## 用户决定（2026-12-14）

- Q-A1 是：两张白名单合并为一项可信扩展声明能力，只限可信标准源。
- Q-A5 a：用户源码声明扩展用专用码 L0176；L0076（`inout` receiver，Phase 1）与 L0164（可信源中超出集合）保留。
- Q-A4：`inout` receiver 留第二批；Q-A3：用户扩展留 v2。
- Q-A2 a（扩展属性）是新增语法，须先过 F5 门禁，不在本片。

## 范围

1. 准入：可信标准源中，receiver 为 Guide 05 表内类型、mode 为 `borrow`、结果为 owned 值（或 N1a carrier）的扩展
   声明全部可绑定，不再要求函数名或签名出现在白名单。现有 String 与 N1a 扩展改走同一准入，行为不变。
2. 拒绝：非可信源扩展声明一律 L0176（primary 为 receiver 类型）；可信源超出集合仍 L0164。
3. 查找：成员优先且不回退；按 package 显式 import 可见；receiver 规范化类型结构匹配（集合元素可解出扩展类型参数），
   不做 List/MutableList 互配、widening 或可空解包；候选按既有 L0123/L0124。
4. 不发布新的标准库扩展成员（留给 L6b/S3/L16 各自的 Spec）。

## 验收（先写失败测试）

| 项 | 证据 | 结果 |
|---|---|---|
| 现有 String 扩展、N1a take/drop/dropLast 回归不变 | 既有 frontend/native 测试 | 待验 |
| 可信源中新 receiver（标量、`Array<T>`、`MutableList<T>`）与 owned 结果的扩展不经白名单即可绑定并调用 | frontend 定向测试（受信测试源） | 待验 |
| 用户源码 `fun Int.f()`、`borrow fun String.f()`、`fun <T> List<T>.f()` 均报 L0176，不再是 L0164 | frontend 与 native_cli 诊断测试 | 待验 |
| 成员优先不回退、未 import 不可见、`List` 扩展不匹配 `MutableList` receiver、同名同参歧义 L0124 | frontend 定向测试 | 待验 |
| 可信标准扩展在 native 上调用 | native_cli 或标准源测试 | 待验 |

## 剩余不确定性

- 可信源判定沿用现行宿主授权（`is_authorized_text_source` 一类），本片只统一使用点；F6 `extension_binding_kernel`
  的证明范围可能随之调整，需在实现时核对。

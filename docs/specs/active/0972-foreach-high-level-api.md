# SPEC-0972：forEach 与集合高层基础 API（L16，不含 first/last）

> **性质**：交付合同和验收账本 · **状态**：approved · **读取时机**：实现或维护 `koven.algorithms` 的 `isEmpty`/`forEach`/`any` 等成员、Map 扩展 receiver 或集合回调合同时 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | approved |
| 所属 Phase | 2（Map/MutableMap 扩展 receiver 准入与查找）；5（可信标准源 `.ko`）；3 回调与 receiver 借用回归；4 复用既有调用、闭包与迭代 lowering |
| 语言规范 | [Guide 12 只读集合算法与高层基础 API](../../guide/12-collections-destructuring.md#只读集合算法与高层基础-api)（含回调合同 1–6）与 [Guide 05 可信扩展声明](../../guide/05-declarations-callables.md#可信扩展声明)的 Map receiver（v0.87，[启用账本](../../archive/migrations/v0.87-enablement.md)） |
| 路线图 | L16，Z7 |
| 前置 | [SPEC-0966](0966-trusted-extensions.md) 可信扩展声明；S1 可变捕获；N04 Borrow 函数形参的 callable view |

## 用户决定（2026-12-14）

[提案 §9](../../proposals/v1-undefined-surfaces.md#9-裁定结果2026-12-14)：G1 是（首批成员如下；`containsKey` 只作 `contains` 的别名）；
G2 是（Borrow 回调、同步非逃逸、元素 Borrow 交付、回调内 `return` 只结束本次回调、不能 `break`/`continue` 外层）；
G3 有条件是、放批次 C（`first`/`last` 不在本片）；F1 a（`koven.algorithms`，显式 import）；F2 只读算法四种 receiver 对齐。

## 范围

**顺序容器与 View**（`Array`/`List`/`MutableList`/`View` 各声明同一签名，共 32 个声明；以 `List<T>` 为例）：

| 成员 | 签名 |
|---|---|
| `isEmpty`、`isNotEmpty` | `borrow fun <T> List<T>.isEmpty(): Boolean` |
| `forEach` | `borrow fun <T> List<T>.forEach(action: (T) -> Unit): Unit` |
| `forEachIndexed` | `borrow fun <T> List<T>.forEachIndexed(action: (Int, T) -> Unit): Unit` |
| `any`、`all`、`none` | `borrow fun <T> List<T>.any(predicate: (T) -> Boolean): Boolean` |
| `count` | `borrow fun <T> List<T>.count(predicate: (T) -> Boolean): Int` |

**Map 与 MutableMap**（各声明同一签名，共 8 个声明）：

| 成员 | 签名 |
|---|---|
| `isEmpty`、`isNotEmpty` | `borrow fun <K : Hashable, V> Map<K, V>.isEmpty(): Boolean` |
| `forEach` | `borrow fun <K : Hashable, V> Map<K, V>.forEach(action: (K, V) -> Unit): Unit` |
| `containsKey` | `borrow fun <K : Hashable, V> Map<K, V>.containsKey(key: K): Boolean`（= `this.contains(key)`） |

**语言基底改动（v0.87 显式写出）**：Guide 05 可信扩展 receiver 集合增加 `Map<K, V>`、`MutableMap<K, V>`，
两者互不匹配；键位置仍受 `Hashable` 准入。回调合同 1–6 写入 Guide 12，S3 与本片共用。

## 设计与实现落点

1. **lang-frontend（前端改动）**：
   - `crates/lang-frontend/src/type_checking/compilation_unit/signatures/trusted_extension.rs`：`is_trusted_extension_receiver`
     接纳 `IntrinsicTypeConstructor::Map`/`MutableMap`（两个类型实参，各自为具体类型或扩展自身类型参数），键类型参数须带
     `Hashable` 上界，否则沿用 L0161；超出集合的可信源声明仍 L0164，用户源码仍 L0176。
   - `crates/lang-frontend/src/type_checking/compilation_unit/bodies/checker/calls/trusted_extension.rs`：`trusted_receiver_matches`
     与 `trusted_extension_receiver_types` 支持双参数 intrinsic receiver 的结构匹配；Map 的内建成员（`size`、`contains`、`get`、
     `put`、`remove`、`requireValue`、`withValue`、`consume` 等）按“成员优先、不回退”先于扩展。
   - `crates/lang-frontend/src/type_checking/trusted_extension.rs`：receiver 模板记录两个元素位置（若当前只容纳单元素）。
2. **lang-std**：新增 `crates/lang-std/koven/algorithms/iteration.ko`（`package koven.algorithms`），40 个 `borrow fun`：
   顺序容器以 `for` 遍历（`forEachIndexed` 自计索引，`any`/`all`/`none` 结果确定即 `return`）；Map 以
   `for ((key, value) in this) { action(key, value) }`、`this.size == 0`、`this.contains(key)` 实现。
3. **lang-cli**：`crates/lang-cli/src/standard_sources.rs` 追加该源并授予可信扩展身份（复用现有授权，不新增第二套），
   `standard_sources/tests.rs` 补身份用例。
4. **lang-codegen**：预期不改；若 Map receiver 的 `this` 在 `unit_lower.rs` 合成 Borrow 参数路径未覆盖双参数 intrinsic，按需补齐并在
   `crates/lang-codegen/src/ssa/trusted_extension_tests.rs` 加一例。

## 验收（先写失败测试）

| 项 | 证据 | 结果 |
|---|---|---|
| 可信源 `Map`/`MutableMap` receiver 扩展可绑定；用户源码同形声明报 L0176；`Map` 扩展不匹配 `MutableMap` receiver；Map 内建成员优先 | — | 未开始 |
| 未 import 不可见；四种顺序 receiver 与两种 Map receiver 均可调用 | — | 未开始 |
| `forEach` 可变捕获局部 `var` 求和；`forEachIndexed` 索引从 0 起，`View` 为相对偏移 | — | 未开始 |
| `any`/`all`/`none` 短路（回调打印观察停止点）；空 receiver 结果分别为 `false`/`true`/`true`；`count` 全量计数 | — | 未开始 |
| Map `forEach` 按插入序交付 Borrow 键值（`String` 键值不移出；nullable `V` 收到 `null`）；`containsKey` 与 `contains` 一致 | — | 未开始 |
| 回调内修改同一容器报 L0135；回调内 `return` 只结束本次回调；回调内 `break` 被拒绝 | — | 未开始 |
| 回归：`cargo test -p lang-frontend`、`native_cli` 定向（含 map 与 range 过滤）、`kovenc standard_sources`、`check_docs` | — | 未开始 |

## 剩余不确定性

- 现有扩展 receiver 匹配按单元素集合实现；双参数 Map receiver 的模板与推导入口改动量需实现时确认。
- `isEmpty` 等须 import `koven.algorithms` 才可见，与 Kotlin（成员，自动可见）不同；这是 F1/G1 的直接结果，不在本片改变。

## 非目标

`first`/`last`（批次 C）、`String.isEmpty`（Q-X1 a）、其他 Map 高层成员（`keys`、`values`、`getOrDefault` 等）、顺序容器 `in`、新增诊断码。

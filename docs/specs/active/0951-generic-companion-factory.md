# SPEC-0951：泛型 class 的 companion 泛型工厂原生构建

> **性质**：实现合同与验收账本 · **状态**：in-progress · **读取时机**：维护泛型 companion 调用的实例规划或泛型 class heap 字段借用时 · **唯一真源**：本有界切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4（Unit → typed SSA Refine） |
| 路线图 | [N06](../../roadmap/by-stage.md#p2-补齐现有-guide-能力) |
| 语言规范 | [Guide 08 companion](../../guide/08-class-family-members.md#companion-与关联成员)、[Guide 所有权](../../guide/10-ownership-borrowing-drop.md) |
| 前置 Spec | [SPEC-0818](0818-static-companion-native.md) |
| 语言语义变更 | 否 |

## 问题与根因

`class Box2<T>(val v: T) { companion { fun <T> of(own v: T): Box2<T> = Box2(v) } }` 配合
`Box2.of(3)`：`kovenc check` 通过，`kovenc build` 报内部模型错误
`InvalidModel: frontend lowering failed with MissingFact`。frontend 事实齐全，缺口在 codegen 的两处消费：

1. **析构可达性把 companion 限定名当作值根**（MissingFact）。frontend 把限定名 `Box2` 的表达式类型发布为
   模板类型 `Box2<T>`（T 为外层 class 的类型参数）。实例规划的 `plan_instance_deinits` 遍历模板范围内
   全部表达式类型，调用方 `main` 没有该外层 T 的代换，`resolve_concrete_type` 报 MissingFact。
   runtime layout 规划早已用 `static_call_callees` 排除这些 companion 限定名（SPEC-0818），析构规划漏了同一排除。
   与泛型函数单态化、companion 静态角色代换、`own` 移交事实均无关。
2. **泛型 class heap 字段借用被一律拒绝**（UnsupportedNode）。修复 1 后 Int 实参可运行；String 实参的
   `println(b.v)` 需要从泛型调用返回的 `Box2<String>` 局部借出 String 字段，`heap_field_index` 只接纳
   非泛型 class。顶层泛型工厂 `fun <T> make(own v: T): Box2<T>` 同样受此限制，与 companion 无关。

## 范围

- 析构规划与 runtime layout 规划共用同一 companion 限定名排除（按模板源单元与范围收集，不新增语义判断）。
- heap 字段定位对泛型 class 实例按 frontend 已发布的 concrete 字段布局（`resolve_nominal_runtime_field_types`）
  核对字段符号与类型；非泛型 class 的 concrete 字段即模板字段，行为不变。
- 全程走普通 Unit → Refine 路径，不经 Compatibility。

非目标：借用形参 `Box2<String>` 的字段借用（另一路径 `borrowed_heap_receiver`，仍为结构化 UnsupportedNode）、
value class/enum 泛型字段、Guide 变更。

## 验收

| 验收项 | 定向命令 | 本地结果（macOS） |
|---|---|---|
| Int 实参 companion 工厂，单文件 + `package app` 项目 build+run | `cargo test -p lang-cli --test native_cli companion_generic_factory` | 实现前红：单文件 build 报 `InvalidModel ... MissingFact`；实现后绿 |
| String 实参 companion 工厂，双入口 build+run | 同上 | 实现前红（同上 MissingFact）；仅修复 1 时手动复现为 `UnsupportedSource ... UnsupportedNode`；实现后绿 |
| 顶层泛型工厂返回值借出 String 字段两次，双入口 | 同上 | 实现前手动复现 `UnsupportedNode`；实现后绿（3/3） |
| 主干合并候选的双平台 CI | GitHub Actions | 待跑 |

# SPEC-0946：普通类的可空标量字段布局

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：维护普通类的可空 Copyable 标量字段 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4 |
| 基点 | `5034c770e` 的 main |
| 路线图 | [N03](../../roadmap/by-stage.md#p2-补齐现有-guide-能力) |
| 前置 Spec | [SPEC-0764](0764-recursive-class-refine-storage.md) |
| 语言规范 | [Guide 09](../../guide/09-nullability-errors.md)、[Guide 11](../../guide/11-copyability-layout-construction.md) |
| 表示合同 | [ADR-0033](../../adr/accepted/0033-inline-nullable-representation.md) |
| 语言语义变更 | 否 |

## 交付

普通类的直接可空字段类型为 Copyable 标量（Boolean、Char、Float、Double 及八种整数位宽）时，
运行时字段布局 recipe 予以准入。字段沿用 type mapper 既有的 ADR-0033 内联可空布局，即存在位
加内联标量载荷，与泛型 `T?` 代入标量时相同，不新增布局或 SSA 操作。构造、字段读取、判空收窄、
函数参数与返回以及 `var` 字段重新赋值均复用既有 Unit → Refine 路径。

这是 `koven.io.DirectoryEntry` 的前置：与之同形的类（String 名称、枚举 kind、`size: Long?`）
现可原生构建运行。

非目标：`Directory.list` 本身；`Unit?` 与枚举等其余可空字段内层；Guide 变更。

## 验收

- 实现前，`kovenc check` 通过，但单文件 `kovenc build` 报
  `native object UnsupportedSource: frontend lowering failed with UnsupportedNode`。拒绝点为
  `resolve_nominal_runtime_field_types` 的字段 recipe 门禁。SSA 路由用例断言 Refine 时失败。
- 原生回归 `nullable_scalar_class_fields_build_and_run_in_single_file_and_package_project`
  覆盖单文件和 `package app` 项目两个入口。用例检查 DirectoryEntry 同形类的传值、传 null、读取、
  收窄、参数与返回，以及 Int、Boolean、Double、Char 字段和 `var hits: Int?` 的两次赋值。
- SSA 用例 `nullable_scalar_class_field_refines_with_the_inline_presence_layout` 核对普通 Unit
  进入 Refine。该用例同时核对 payload 字段为无 niche 的 `InlineNullable<i64>`，以及 LLVM 校验通过。
  既有边界用例把 `Int?` 字段从拒绝列表移到正向布局断言，Rc、Box、枚举与泛型的可空字段仍拒绝。
- 合入含 SPEC-0944 的 main 后，删除[已知限制页](../../tutorials/known-limitations.md)的 `nullable-scalar-field` 条目及清单行。该条原限制源码经本分支 `kovenc run` 输出 `a` 并退出 0；`scripts/check_known_limitations.py` 用本分支 kovenc 复现其余 3 条。
- 本地 macOS arm64 的定向测试、fmt、clippy、conformance 门禁与文档门禁结果记录在 PR 中。
  正式双宿主 CI 待验。

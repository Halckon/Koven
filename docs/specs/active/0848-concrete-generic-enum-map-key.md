# SPEC-0848：闭合泛型 Copyable 枚举 Map 键

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：维护闭合泛型枚举 Map 键时 · **唯一真源**：本片实施与验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | Phase 2、4 |
| 前置 Spec | [SPEC-0821](0821-copyable-enum-map-keys.md)、[SPEC-0844](0844-concrete-generic-value-map-key.md) |
| 路线图 | [L1](../../roadmap/by-stage.md#p3-语言增量) |
| 语言规范 | [Guide 03 值语义能力](../../guide/03-types-generics.md#值语义能力)、[Guide 12 Map 查询](../../guide/12-collections-destructuring.md) |

## 实施

Phase 2 通过既有闭合类型查询确认根枚举的实际参数，按声明参数身份解析直接载荷。
Copyable 的具体枚举可作 Map 根键。所有变体的实际载荷须属于现有八种整数、Boolean
或 Char 布局，允许无载荷变体。Phase 4 使用既有具体枚举布局和标记联合体的键哈希、
等值路径。开放参数、当前范围外的嵌套载荷与 MoveOnly 泛型枚举沿现行拒绝路径。

## 验收

- 封存父树 `023c8c98c721bc3b1bc334a21ef33ea3b68da7aa`（未提交的本地候选树，无法直接检出；本账本随交付提交 [`1112cd3eed`](https://github.com/Halckon/Koven/commit/1112cd3eed4a285b32e6af397f662c3032fb33a1) 入库） 的 macOS 编译器对原
  `Key<Long>` Map 用例的单文件与项目入口均报 `L0161`。同一闭合枚举的构造及普通
  等值、等载荷的非泛型枚举 Map 对照在两入口分别通过。
- 回归复用原源码，校验相等键覆盖、同值异标签、空变体及 Long 高位。在同一程序中
  分别构造 Long 与 Boolean 实例，保留固定 Char 载荷的检查。Phase 2 覆盖签名、构造、
  Hashable 上界，及开放参数、嵌套布局、Float 和 MoveOnly 拒绝。
- macOS Phase 2 的 41 项 Map 类型回归通过。原用例与多实例对照在 macOS arm64、
  固定 Linux x86_64 的单文件及项目入口均通过。

原生回执来自同批验证树。交付补丁移除了另一个 Map Elvis 早退切片，保留本片的实现和测试。正式 CI 待验。

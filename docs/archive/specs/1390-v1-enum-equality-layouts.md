# SPEC-1390：枚举判等覆盖嵌套布局与收窄后的操作数

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `when` 分支内的 `a == b` 或含嵌套枚举载荷的判等时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `27ebd548b` |
| 所属 Phase | 4 |
| 路线图 | [L1](../../roadmap/by-stage.md) |
| 规范 | [Guide 03 值语义能力](../../guide/03-types-generics.md#值语义能力)、[Guide 08](../../guide/08-class-family-members.md)；不改语言语义 |

前端早已接受下列比较，原生阶段却报 `UnsupportedNode`。思路与用例来自旧分支的 SPEC-0652、0657、0660。

## 目标与边界

- `when (left) { is C -> left == right }`、`this == other` 与两侧都收窄的比较：读取的仍是整个枚举值，也可与 `E?` 比较。
- 判等计划按存储逐层展开：枚举、value class、可空层可以任意嵌套，同一布局可在多个变体中重复出现，叶子可以是浮点、`Unit`、Range 或 String。
- 原先三套分支（枚举载荷、枚举内值类、MoveOnly 字段）各自限制层数，现合并为一个递归。比较次序不变：先变体，再按声明顺序比较活动载荷，不同变体不读载荷。
- 枚举载荷随之接受 `Enum?`，枚举载荷中的 value class 可以含枚举或可空枚举字段；此前构造这种值即报 `UnsupportedNode`。
- 载荷只有一个值的可空层（如 `Unit?`）只比较存在位。

### 显式边界

- 展开以节点数为上限（1024）。布局体量会随重复嵌套成倍增长，超过上限仍报 `UnsupportedNode`，不生成巨大的控制流。
- `Box<T>`、`Array<T>`、`List<T>`、`MutableList<T>` 的判等，以及含这些字段的结构类型，仍未接通。

## 验收

`enum_equality`（两个原生入口）与 `value_class_equality` 通过，覆盖：先变体后载荷的次序、同一布局重复与多层嵌套、String 载荷的借用比较、泛型实例中收窄后的比较、与 `E?` 比较，以及超过节点上限仍报 `UnsupportedNode`。

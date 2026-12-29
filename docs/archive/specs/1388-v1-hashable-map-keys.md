# SPEC-1388：Map 键按 Guide 03 的 Hashable 准入

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `Map<Unit, V>`、`Map<T?, V>` 或结构键的准入与命中时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `27ebd548b` |
| 所属 Phase | 2、4、5 |
| 路线图 | [L1](../../roadmap/by-stage.md) |
| 前置 | [SPEC-1390](1390-v1-enum-equality-layouts.md) |
| 规范 | [Guide 03 值语义能力](../../guide/03-types-generics.md#值语义能力)、[Guide 12](../../guide/12-collections-destructuring.md)；不改语言语义 |

Guide 03 的能力表已规定这些类型是 Hashable，前端报 L0161 属于实现缺口。思路与用例来自旧分支的 SPEC-0664、0672、0674、0720。

## 目标与边界

- 可作键：`Unit`；`T?`（`T` 满足时，含 `String?`、`Range?`、可空值类与枚举）；全部字段或载荷满足的 value class 与 enum，层数、泛型与 MoveOnly 不限。
- `<T : Hashable>` 上界与 Map 键使用同一判定；`Map<K?, V>`、`Map<Key<K>, V>` 在 `K : Hashable` 时可写在泛型签名中。
- `Equatable` 改用同一套结构规则，叶子另含浮点；Hashable 因此总是蕴含 Equatable。
- `put`、覆盖、`remove`、`contains`、`[]`、遍历、`withValue`、`requireValue` 均可用；null 与零值、空串是不同的键。
- MoveOnly 的 `T` 可用于 `T?` 键：放入时移入可空层，查询时原地借出具名键（已判空的名字，或与 `String?` 同布局的 `String`），临时值由该次查询析构。
- 可空键先比较存在位，仅在非空时读取载荷；`Unit` 键恒等、占零大小存储。value class 因此也能含 `Unit` 字段。

Guide 03 表格中「现行前端拒绝 `Unit`」一句描述的是实现状态，随实现就地删除；规则未变，版本号不变。

### 显式边界

- `Box<T>` 键按 Guide 12 不接纳；浮点、普通 class、`Rc`、容器、函数值以及没有 `Hashable` 上界的 `T` 仍报 L0161。
- 裸 `null in map` 没有期望类型，仍报 L0083；`map[null]`、`put(null, v)` 可用。
- 以 Map 自身作条件的 `when (key) { in map -> }` 只支持 `Int?` 可空键，本片未扩大。
- 类型为 `Nothing?` 的局部（`val absent: Nothing? = null`）作查询键或实参仍报 `UnsupportedNode`；基线上与键类型无关，本片未改。
- 名字类型为非空 MoveOnly 值类或枚举时，不能直接查询 `T?` 键（须先绑定为 `T?`）；以 MoveOnly 字段（`m[h.name]`）作查询键也未接通，基线上 `Map<String, V>` 同样如此。两者均报 `UnsupportedNode`。
- 泛型形参类型是组合类型的函数（如 `fun <K : Hashable> f(m: Map<K?, V>)`、`Map<Key<K>, V>`）通过前端检查，原生调用仍报 `UnsupportedNode`；基线上 `MutableList<T?>`、`Map<Int, T?>` 形参同样如此。
- `Map<K, Unit>`（值为 `Unit`）仍不支持。

## 验收

- 准入：`type_map` 58 例通过。浮点、普通 class、`Rc`、`List`、`Map`、函数值、`Box<T>` 及其可空或嵌套形式、无上界或 `Equatable` 上界的 `T` 作键均报 L0161。
- 原生：`hashable_map_keys` 覆盖单文件与项目两个入口，含 200 个键扩容后命中、null 与 0 / 空串区分、`withValue`、`requireValue` 与遍历。
- 释放：`native_nullable_string_keys_release_each_key_and_query_once`（10 次分配）与 `native_present_owned_values_serve_as_nullable_keys_once`（14 次分配，含求值中提前返回）在 `-O0` 与 `-O2` 下逐指针核对，各释放一次。
- 旧分支 10 个程序中 9 个通过；余下一个使用裸 `null in map`，按上文保留 L0083。
- kani 证明 `verify_codegen_map_key_kind_exhaustive` 通过。

## 后续更新（2026-12-28）

在合入 #997、#999、#1002 后的 `feature/v1-batch28` 上实测，“显式边界”中有两条已不符合现状：

- `when (key) { in map -> }` 的可空键不限于 `Int?`：`Long?`、`Boolean?`、`Char?`、可空且可复制的值类与枚举（含带载荷的 case）都可用，null 主体能命中 null 键。`String?`、可空的 MoveOnly 值类，以及 `IntRange`（可空与否）作键时仍报 `UnsupportedNode`；`if (key in map)` 可用于 `IntRange?`。
- 以 MoveOnly 字段作查询键已接通，由 [SPEC-1424](1424-v1-survey-repairs.md) 与 [SPEC-1392](1392-v1-field-containers.md) 完成：`m[h.name]` 可用于 `String`、`String?`、值类与枚举键。

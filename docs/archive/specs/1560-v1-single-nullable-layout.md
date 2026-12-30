# SPEC-1560：一个程序里 `V?` 只有一种布局

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `MutableMap.remove` 结果的布局、独占 `V?` 的判空，或带可空元素的容器构造走哪条降级路径时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `9217ef169`（[SPEC-1524](1524-v1-recursive-container-storage.md)、[SPEC-1525](1525-v1-n03-nullable-owner-fields.md) 之后） |
| 所属 Phase | 4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md)、[Guide 12](../../guide/12-collections-destructuring.md)；不改语言语义 |
| 布局依据 | [ADR-0017](../../adr/accepted/0017-nullable-handle-ssa-abi.md)、[ADR-0033](../../adr/accepted/0033-inline-nullable-representation.md) |

## 问题

程序里只要有 `MutableMap<K, V>.remove`，独占的 `V` 对应的 `V?` 就登记为 Map 结果布局：一个另行注册的
`{存在位, 载荷}` aggregate。`when (x) { null -> …; else -> … }` 按普通可空布局生成，于是同一程序别处的
`V?` 形参、循环元素报 `InvalidModel`；`V` 为枚举时，下标元素与字段也报。受影响的 `V` 是带自有载荷的枚举、
独占值类、`List`、`MutableList` 与 `Array`，不限于枚举。`if (x == null)` 与具名局部不受影响。

## 决定

独占 `V` 的 `remove` 结果直接用 ADR-0033 的普通内联可空布局，不再登记 Map 结果：

- 枚举与值类为 `{存在位, 载荷}`，物理形状与原 aggregate 相同；顺序容器为空指针 niche。缺值为全零。
- 判空、收窄、Elvis、`!!`、存入容器与析构都走普通 `V?` 已有的路径，不需要为 `remove` 另写分支。
- `val b = removed == null` 这类取布尔值的判空，对所有自有的独占内联 `V?` 只读一次存在位；原先只有 String 与 Map 结果如此，
  其他 `V?` 先分支再汇合，析构在两条边各生成一次。
- 普通 class、`Box`、`Rc` 仍为空指针 handle，`String` 仍为空指针 niche，`Map` 仍为它自己的可空布局。
- 普通可空布局不登记的独占值（如 channel 端点）保留 Map 结果布局。
- Copyable `V` 不变：`m[k]`、`m.get(k)` 与 `remove` 仍交付 Map 结果布局，其读取点已成对支持。

没选的方案：让每处判空、收窄都兼容 Map 结果布局。两种布局的物理形状相同，差别只在登记身份，
这样做要在形参、循环元素、下标、字段四处 `when` 各加一支，以后每个新的 `V?` 读取点还要再加，漏一处就是同类缺陷。

### 验证器

`MapRemove` 与 `MapRemoveInout` 原先只为 `String` 接受内联可空结果。现在接受任何满足下面三条的内联可空：

1. 载荷类型就是 Map 的值类型；
2. 载荷为 MoveOnly；
3. niche 是该载荷唯一的选择（`inline_nullable_niche`）。

三条合起来保证结果与 `NullableWrap`、`NullableNull` 产生的 `V?` 是同一类型，后续的判空、取出、析构由既有规则检查；
移出的值只经这个结果交付，Map 槽位已标记删除，不会再次析构。Copyable 载荷仍被拒绝：它的读取点按 Map 结果布局取值。
原先接受的四种结果不变。

## 直接遍历带可空元素的临时容器

`for (x in listOf<W?>(null, W.N)) { if (x == null) … }` 报 `MissingFact`，原因与判空无关：循环体只写 `println("a")` 也失败，
`listOf<Int?>(null, 1)` 同样。遍历临时容器的函数默认走旧降级路径，除非函数里有只有 Refine 能降级的写法；
旧路径按实参自身的布局建容器，不会把 `null` 与 `v` 装入可空元素。`when (x)` 恰好属于那类写法，所以不报错。

现在“元素须装入可空层的容器构造”也列为只有 Refine 能降级的写法。旧路径遇到它必然报错，改走 Refine 不影响原先能编译的程序。
同一函数里先写 `val xs = listOf<Int?>(null, 1)` 再遍历别的临时容器，也一并修复。

## 核对：缺值载荷是否会被读取

`List<V?>` 判等不读缺值载荷。`build_key_equal` 与 `build_key_hash` 先用 `nullable_map_key_payload` 识别内联可空与已登记的
Map 结果，由 `NullableKey` 比较存在位，两侧都有值才取载荷；逐字段比较的 Aggregate 分支只到达普通 aggregate。
`Map?` 的可空布局不在识别范围内，但 `Map` 不支持判等，前端已拒绝。另外缺值由 `const_zero` 产生，本来就不含未初始化数据。

## 仍不支持

- `when` 的主体直接是产生值类或顺序容器 `V?` 的临时值：`when (g(1)) { null -> …; else -> … }`、`when (m.remove(1)) { … }`
  报 `UnsupportedNode` 或 `MissingFact`，程序里没有 `remove` 时同样；先写 `val x = g(1)`。枚举与普通 class 可用。

## 验收

- `native_cli single_nullable_layout`（7 例，均跑两个原生入口）：枚举与值类两种 `V`，覆盖形参、返回值、局部、循环元素、
  下标元素、字段的 `when` 与 `if`；`remove` 结果的判空、Elvis、`!!`、入容器与跨函数返回；临时容器来源；递归枚举与
  `List<P>?`；按存在位判等；每例核对析构次序。
- `ssa::verify_ownership_tests::removed_value`：验证器接受三种独占载荷，拒绝其他载荷、错误 niche 与 Copyable 载荷。

## 本地实测

macOS arm64；只选相关用例，其余交给 PR 的 CI。

| 检查 | 结果 |
|---|---|
| `lang-codegen --lib`：`ssa:: nullable map_` | 3735 过，0 败，126 忽略（原有） |
| `lang-cli --test native_cli`：`map recursive_storage accepted_source nullable tested_fields` 与循环来源、收窄、判等相关用例 | 原有用例无失败，2 忽略（原有） |
| `lang-cli --test native_cli single_nullable_layout` | 7 过，0 败 |
| 7 种独占 `V`（含对照用的普通 class）× 26 种写法，各有带、不带 `remove` 两版 | 364 个程序中 348 个可编译；两版输出一致；旧编译器能编译的 290 个输出不变 |
| 全仓 400 个带 `main` 的 `.ko` 新旧对照 | 退出码、诊断与输出全部一致 |
| 17 个程序的 `leaks --atExit` | 0 泄漏 |
| `scripts/check_known_limitations.py` | 22 条仍复现；本片解除的两条已删除 |
| `lang-codegen`、`lang-cli` 的 clippy（`--all-targets -D warnings`） | 通过 |

不能编译的 16 个是“仍不支持”所列的临时主体。未跑全量 native 测试与 Linux，留给 PR 的 CI。

## 发现但未处理

`MutableMap<K, E>.remove` 的值类型 `E` 为 Copyable 枚举时报 `UnsupportedNode`，与本片无关：
准入列表 `refine/subset/map.rs::map_remove` 没有列出 Copyable 枚举，`m[k]` 可用。

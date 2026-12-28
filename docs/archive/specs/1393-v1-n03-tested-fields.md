# SPEC-1393：字段与载荷作判空操作数和 `when` 主体

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `h.next == null`、`h.e is C`、`when (h.f)` 的支持范围或析构次序时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | [SPEC-1378](1378-v1-n03-narrowed-captures.md) |
| 所属 Phase | 3–4 |
| 路线图 | [N03、N08](../../roadmap/by-stage.md) |
| 规范 | [Guide 06](../../guide/06-blocks-control-flow.md)；不改语言语义 |

v1 普查缺口 G2：前端接受这些写法，原生生成却只接受局部与形参，字段作判定对象时报 UnsupportedNode 或所有权暂缓。

## 目标与边界

下列写法里的 `h.f` 指对象字段：`this.f`、裸写的 `f`、局部与形参的字段、多级字段、`rc.value.f`、遍历与解构绑定的字段、
临时对象的字段，以及已收窄的枚举与 `Result` 载荷（`e.s`、`r.error`、`r.success`）。

| 字段类型 | `== null` / `!= null` | `is` / `!is` | `when` 主体 |
|---|---|---|---|
| 可空标量、可空 Copyable 值类 | 支持 | – | `null`、等值条件、`else`；只有 `null` 与 `else` 时同样支持 |
| Copyable 枚举及其可空形式 | 支持 | 支持 | `null`、`is` / `!is`、无载荷 case 的等值条件 |
| `String`、`String?` | 支持 | – | `null`、字面量、名字、插值与提前退出的表达式 |
| 带 String 或资源载荷的枚举及其可空形式 | 支持 | 支持 | `null`、`is` / `!is` |
| 可空的对象、含 String 的值类，以及 `value class` 里的可空容器 | 支持 | – | `null`、`else` |

- 空值不与任何 case 相等：`h.f is C` 为 `false`，`h.f !is C` 为 `true`。
- `borrow val e = h.e` 与共享形参一样可判空、收窄与作主体。
- 普通 `class` 可以持有非泛型枚举的可空字段（此前只有 `value class` 可以）。

### 借用与析构

- 判空与标签判定只在读取标记期间借用字段，读完即归还，之后按标记分派。因此分支可以改写该字段；旧值在赋值时析构一次。
- 文本主体的借用跨全部条件，在选中或最后一个条件落空时归还；条件里移动所有者或改写该字段仍报 L0135。
- 临时父对象（`mk().e`、`mk().name`）在标记读出或条件选定后、进入分支之前析构。
- Copyable 字段先按值读出，临时父对象随这次读取析构，标记取自复制出的值。
- 字段不是稳定 smart-cast key：分支里读载荷仍报 L0113，把字段当非空值使用仍报 L0165 或 L0085，移出字段仍报 L0132。
- 因此判定不留下可沿用的事实。分支里经方法、`inout` 实参、字段赋值或重绑所有者改写后，再判会重新读取字段；
  `borrow val` 名字收窄期间改写原字段报 L0135。

### 显式边界（未纳入本片）

- 容器元素及其字段作主体或 `is` 操作数：`when (xs[0])`、`xs[0].e is C`、`when (xs[0].name)`；元素的字段判空可用。
- `box.value.f` 作判空操作数、`is` 操作数或主体；`rc.value.f` 可用。
- MoveOnly 枚举主体的等值条件 `E.Add ->`；改写 `is E.Add`。
- 与字段无关、仍未支持的局部与形参形状：可空枚举的 `e is C`，以及 `when (e) { null -> …; is C -> … }`（枚举为 MoveOnly 时）。
- `when` 文本条件里的 `?`（`g()? ->`），局部主体同样不支持。
- 函数里有区间视图绑定（`borrow val v = xs.drop(1)`）时不能使用带主体的 `when`，主体是局部时也一样。
- 普通 `class` 的可空容器、Map 与 `Rc` 字段仍不能声明，因此也无从判空；`value class` 字段可用。
- 只在一个分支里移走带 `deinit` 字段的 `own` 所有者报所有权暂缓；条件换成 `Boolean` 字段也一样，归 E2/E3。

## 验收

- `native_cli tested_fields`（11 例，正例均跑两个原生入口）：
  - 判空不移动字段；程序里没有别的 `Int`、`Boolean` 时也能判定；Copyable 可空字段的 `null` / `else` 主体与 `is`。
  - 枚举字段与 `r.error` 按 case 选择；文本主体的提前返回与移动所有者；多级、值类、Rc、遍历绑定与 `borrow val`。
  - 分支里经方法、`inout`、赋值与重绑改写后重新读取；`?`、`continue`、`break` 离开分支时各析构一次。
  - 分支里写同一对象的 Map、借出兄弟容器（与 SPEC-1392 的接收者路径同用）。
  - 七个相邻负例的诊断码。
- `basic_unit_ownership::field_subject_borrows_its_owner`：文本字段主体不再暂缓。
- 原先断言「字段主体不支持」的用例改用仍未支持的元素主体 `when (items[0])`。
- `field_replace_single_nullable_layout…` 与 `nullable_field_subject_lowers_without_narrowing_the_field`：枚举可空字段的布局，以及分支里字段仍是可空类型。

## 本地实测

macOS arm64，与 [SPEC-1392](1392-v1-field-containers.md)、[SPEC-1395](1395-v1-n03-loop-binding-narrowing.md) 合并后的代码；只跑相关目标。

| 检查 | 结果 |
|---|---|
| `lang-cli --test native_cli`：`tested_fields field_containers loop_binding when nullable result_ narrowed enum_ element_fields` | 579 过，0 败 |
| `lang-cli --test project_cli`：`when nullable field enum result` | 48 过，0 败 |
| `lang-frontend` 全部目标 | 4965 过，1 败，23 忽略 |
| `lang-codegen --lib`：`when nullable lower_frontend type_plan field_ refine_subset container_operation tagged enum_` | 1759 过，1 败，8 忽略 |
| 判定、改写、提前退出与临时父对象程序的 `leaks --atExit` | 31 个程序，0 泄漏，析构次序相符 |
| 三个 crate 的 clippy（`--all-targets -D warnings`） | 通过 |

两处失败的测试和它们检查的实现都与本片无改动，来自所合入的批次：

- `nullable_map_tuple_value_comparison_uses_the_exact_shared_component` 仍断言 List 的 `for` 绑定不进入稳定流，与 SPEC-1395 不符。
- `only_live_exclusive_field_loans_write_maps_and_reach_inout_parameters` 断言的校验文案与 `map_inout.rs` 不一致。

未跑全量 native 测试与 Linux，留给 PR 的 CI。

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

- 判空：任意 MoveOnly 可空字段可与 `null` 比较，含对象、容器、值类与枚举；多级字段、`this`、`rc.value.f`、遍历绑定的字段与临时父对象同样可用。
- 标签判定：带 String 或资源载荷的枚举字段、可空枚举字段与 `Result` 的 `r.error` / `r.success` 可作 `is` / `!is` 操作数和 `when` 主体。空值不与任何 case 相等。
- 文本主体：String 与 `String?` 字段可作 `when` 主体，条件可以是字面量、名字、插值与提前退出的表达式。
- `borrow val e = h.e` 与共享形参一样可判空、收窄与作主体。
- 普通 `class` 可以持有非泛型枚举的可空字段（此前只有 `value class` 可以）。

### 借用与析构

- 判空与标签判定只在读取标记期间借用字段，读完即归还，之后按标记分派。因此分支可以改写该字段；旧值在赋值时析构一次。
- 文本主体的借用跨全部条件，在选中或最后一个条件落空时归还；条件里移动所有者或改写该字段仍报 L0135。
- 临时父对象（`mk().e`、`mk().name`）在标记读出或条件选定后、进入分支之前析构。
- 字段不是稳定 smart-cast key：分支里读载荷仍报 L0113，把字段当非空值使用仍报 L0165，移出字段仍报 L0132。

### 显式边界（未纳入本片）

- 容器元素及其字段作主体或 `is` 操作数：`when (xs[0])`、`xs[0].e is C`、`when (xs[0].name)`；元素的字段判空可用。
- 局部或形参的可空 MoveOnly 枚举 `when (e) { null -> …; is C -> … }`，以及 MoveOnly 枚举主体的等值条件 `E.Add ->`、调用结果的 `mk() is C`，与字段无关，仍未支持。
- 函数里有区间视图绑定（`borrow val v = xs.drop(1)`）时仍不能使用 `when`。根因是借用绑定的整函数控制流准入（`borrow_result_support::binding`），不在判定对象上。
- 普通 `class` 的可空容器、Map 与 `Rc` 字段仍不能声明，因此也无从判空；`value class` 字段可用。

## 验收

- `native_cli tested_fields`（7 例）：判空不移动字段；程序里没有别的 `Int`、`Boolean` 时也能判定；枚举字段按 case 选择、分支改写与临时父对象的析构次数和次序；`r.error` 主体；文本主体的提前返回与移动所有者；多级、值类、Rc、遍历绑定与 `borrow val`；五个相邻负例的诊断码。
- `basic_unit_ownership::field_subject_borrows_its_owner`：文本字段主体不再暂缓。
- 原先断言「字段主体不支持」的用例改用仍未支持的元素主体 `when (items[0])`。
- `field_replace_single_nullable_layout…` 与 `nullable_field_subject_lowers_without_narrowing_the_field`：枚举可空字段的布局，以及分支里字段仍是可空类型。

## 本地实测

macOS arm64，均为定向过滤：

- `native_cli` 首轮 654 例（过滤 when、nullable、result_、field、narrowed 等）全部通过；补上标记类型登记后复跑 154 例（含本片 7 例）全部通过。
- `project_cli` 153 例、`lang-frontend` 三个目标 231 例全部通过。
- `lang-codegen --lib` 过滤 when、nullable、lower_frontend、type_plan：1003 例全部通过；过滤 field_replace 等 101 例，除已修正的一例外全部通过。
- `container_unit_storage_does_not_enable_aggregate_fields_or_shared_payloads` 失败；它在不含本片的构建上同样失败，与本片无关。

未跑全量测试与 Linux，留给 PR 的 CI。

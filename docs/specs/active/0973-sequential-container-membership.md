# SPEC-0973：顺序容器包含性 `in` / `!in`（F7）

> **性质**：交付合同和验收账本 · **状态**：approved · **读取时机**：实现或维护 `Array`/`List`/`MutableList`/`View` 上的 `x in c` / `x !in c` 时 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | approved |
| 所属 Phase | 2（中缀包含性定型与诊断）；3（左右操作数借用）；4（复用既有调用 lowering 与具名实参乱序求值路径）；5 复用可信标准源 `contains` 实现 |
| 语言规范 | [Guide 12 顺序容器包含性](../../guide/12-collections-destructuring.md#顺序容器包含性)与 [Guide 04 `in`/`!in`](../../guide/04-expressions-operators.md#运算符层级与结合性)（v0.92，[启用账本](../../archive/migrations/v0.92-enablement.md)） |
| 路线图 | S3（F7），Z7 |
| 前置 | [SPEC-0980](0980-collection-algorithms-batch-a.md) `contains` 的四种 receiver 实现；[SPEC-0857](0857-map-membership.md) Map 中缀包含性 |

## 用户裁定（2026-12-15）

[提案 §9 第二次补充裁定](../../proposals/v1-undefined-surfaces.md#9-裁定结果2026-12-14)：`x in c` / `x !in c` 作用于
`Array`/`List`/`MutableList`/`View`，是无需 import 的编译器预声明能力，`T : Equatable`；左先右后、各求值一次；按 `contains`
合同比较（IEEE `==`），结果为 `Boolean`，`!in` 取反；不接受可空容器，按类型不匹配报错；诊断沿用 L0084、L0161。
右侧不是可 `in` 类型时现报 L0165，本批不改。

## 范围

| 形态 | 合同（语义以 Guide 12 为准，本 Spec 不复述） |
|---|---|
| `element in c` | `c : Array<T>`、`List<T>`、`MutableList<T>` 或 `View<T>`，`T : Equatable`；结果 `Boolean` |
| `element !in c` | 同上，结果取反 |

诊断：`T` 不满足 `Equatable` 报 L0161（primary 为右操作数）；左侧不可赋给 `T` 报 L0084（primary 为左操作数）；
右侧为上述容器的可空类型报 L0084（primary 为右操作数）。不新增诊断码与语法。

## 可行性证据（2026-12-15，已构建 kovenc，未运行 cargo）

- Map 的 `in`/`!in` 在 native 下正确（`var m = mutableMapOf<String, Int>()` 上 `"a" in m`、`"b" !in m`）。
- `koven.algorithms` 的 `contains` 在 native 下对 `List`/`Array`/`MutableList`/`View`（`take(2)`）及 Int、Long、Double、Char、
  String、value class、Copyable enum 元素均正确；String 临时实参按 Borrow 交付并清理。
- 具名实参乱序（先求值源码第一个实参、再映射到第二个参数槽位）在 native 下保持源码求值顺序：
  `has(e = pick("left", 2), xs = mk("right"))` 先打印 `left` 再打印 `right`。
- 现状：`2 in listOf(1, 2, 3)` 报 L0165。不需要 E2/E3 新能力。

## 设计与实现落点

1. **lang-frontend**：`type_checking/compilation_unit/bodies/checker/map_membership.rs` 旁新增顺序容器分支（或同文件扩展），
   在 `operators.rs` 现有 `check_map_membership` 调用点之后、普通二元检查之前接入：右侧规范类型为四种顺序容器时检查
   `Equatable`（L0161）与左侧可赋值性（L0084），右侧为其可空类型时报 L0084；登记一个“中缀包含性调用”描述符，
   目标为可信标准源中的比较函数实例，实参按源码顺序 `[left, right]` 求值、映射到 `(element, source)` 槽位，附 `negated`。
   不按 import 状态改变可见性，也不把 `contains` 名称注入用户作用域。
2. **lang-std / lang-cli**：绑定目标优先用非扩展的可信顶层函数（与 `transforms.ko` 现有私有 helper 同形，例如每种 receiver
   一个 `fun <T : Equatable> containsElement(source: List<T>, element: T): Boolean`），以复用已验证的“具名实参乱序”调用路径；
   扩展调用路由固定先求值 receiver，不能直接满足先左后右。helper 的可见性只对编译器绑定开放，不新增按名称的 intrinsic。
   `standard_sources.rs` 不新增授权种类。
3. **lang-codegen**：`ssa/refine/subset` 与 `ssa/refine/build` 让 `Binary(In/NotIn)` 节点在携带上述描述符时走普通调用准入与 lowering
   （`subset/callable/arguments.rs` 的槽位映射），`!in` 复用 Map infix 的取反；不新增 SSA 操作。
4. **文档**：实现后同步 Architecture、已知限制页与 conformance probe。

## 验收（先写失败测试）

| 项 | 证据 | 结果 |
|---|---|---|
| 未 import 任何包时四种容器 `in`/`!in` 命中、未命中、首个匹配、`View` 只查视图范围、String 元素、`NaN` 不被包含 | `crates/lang-cli/tests/native_cli/sequential_membership.rs`（新增，先失败：现报 L0165） | 通过：`native_cli sequential_membership` 5/5（`View` 用例只为构造视图 import `drop`）；实现前同类程序报 L0165 |
| 整数字面量左侧：`1 in listOf(1L)`、`1 !in arrayOf(2L)` 合法且结果正确；Map 键同规则回归 | `crates/lang-cli/tests/native_cli/sequential_membership.rs`、`map_membership.rs` | 通过：同上；`map_membership` 4/4、`integer_map_keys` 4/4 回归 |
| 求值顺序：`pick("l") in mk("r")` 先 `l` 后 `r` 各一次；左侧 `?`/`return` 提前退出时右侧不求值 | 同上 | 通过：同上（左侧 `return` 与 `?` 提前退出时右侧不求值） |
| 左侧 MoveOnly 临时值（`nm(2) in names`）以 Borrow 参与并在判定后析构；容器不被消费、判定后仍可用 | 同上 | 通过：同上 |
| `T` 为普通 class 报 L0161；`"a" in listOf(1)` 报 L0084；`1 in nullableList` 报 L0084；各 primary 位置 | `crates/lang-frontend/tests/type_sequential_membership.rs`（新增） | 通过：`type_sequential_membership` 5/5（`View<T>?` 已先报 L0163，故可空用例覆盖 List/Array/MutableList） |
| 回归：Map `in`/`!in`、整数 Range `in` 不变；用户同名 `contains` 不影响 `in` | `map_membership.rs`、`integer_range_values.rs` 及上述新测试 | 通过：`map_membership`、`integer_range` 4/4、`literal_operand` 2/2；用户同名 `contains`/`containsElement` 不参与（前端与 native 用例） |
| 定向门禁：`cargo test -p lang-frontend`、`native_cli` 定向过滤、`check_docs` | 实现时记录 | 通过：`cargo test -p lang-frontend` 全绿；native_cli 定向过滤全绿；`check_docs` 通过 |

验证记录（2026-12-16，基点 13cb01c49，未合入 origin/main）：`cargo fmt --all --check`、clippy（frontend/codegen/cli
`--all-targets -D warnings`）、`cargo test -p lang-frontend`、`kovenc` bin 104/104、codegen `--lib` 过滤
（`map`、`trusted_extension`、`static_call`、`callable_instance`）、native_cli 过滤（见上表及 `collection`、
`structural_map_keys`）、`conformance_gate.py`（181/182 探针、10/10 程序、0 regression）、
`check_known_limitations.py`（9 条复现）、`check_rust_sizes.py`（以唯一 merge-base 46b8bd5a4 为基）、`check_docs.py` 均通过。
conformance probe 未新增（本表未要求）；native_cli 全量未运行。

## 用户裁定（2026-12-15）

1. **整数字面量左操作数随元素类型定型**：采纳。`1 in listOf(1L)` 合法；Map `in` 以键类型定型是现行实现行为，一并补写进 Guide 12。
2. **`when` 分支条件中的顺序容器 `in`**：另开增量，不在本片。
3. **诊断 primary**：采纳本 Spec 的位置（L0161 右操作数；L0084 左侧与 Map `in` 一致；可空容器的 L0084 为右操作数）。

## 后续项（不在本片）

- 右侧不是可 `in` 类型（如 `x in 5`、`x in "abc"`、`Map?`）时现报 L0165，措辞像内部错误；另开 Spec 改为用户诊断。

## 非目标

`when` 分支条件中的顺序容器 `in`；`String` 包含性；`contains` 名称进入内建环境；新增诊断码或语法。

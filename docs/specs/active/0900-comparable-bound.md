# SPEC-0900：Comparable 泛型上界

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护 `<T : Comparable>` 上界与泛型 `<`/`>`/`<=`/`>=` · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 名称与类型检查 |
| 规范依据 | Guide v0.66 Guide 03 值语义能力（`<T : Comparable>` 已启用，L0161） |
| 路线图 | L1 |
| 前置 | SPEC-0896（Equatable 上界）、SPEC-0897（相等准入） |

## 范围

- 标准能力名 `Comparable` 追加在预声明符号末尾（既有符号编号不变），与 `Equatable` 同样绑定为编译器能力。
- 类型实参满足 `Comparable` 的当前子集：八种整数、`Char`、`Float`、`Double`，以及带 `Comparable` 上界的类型参数。不满足时报 L0161（复用 SPEC-0896 的值语义能力 bound 诊断）。
- 泛型体内带 `Comparable` 上界的 `T` 可使用 `<`/`>`/`<=`/`>=`；未约束或其他上界的 `T` 仍报 L0085。
- `Comparable` 上界蕴含 `Equatable`（Guide 03 表中可排序类型都可比较相等），故 `T : Comparable` 可写 `==`。
- compilation-unit 检查器与仅测试用的单文件旧检查器同步。

## 已知缺口

- Guide 03 中 `String` 满足 Comparable，但字符串排序（`"a" < "b"`）尚未接通，当前直接比较报 L0085；本切片相应不把 `String` 计入 Comparable 类型实参，待字符串排序接通后放宽。
- `Char`/`Float`/`Double` 类型实参通过前端检查，但其泛型实例在 codegen lowering 中把参数当作借用读取而失败（`UnsupportedNode`）。该缺口在 SPEC-0896 的 `Equatable` 上界上同样存在，属通用 lowering，本切片不处理。

## 非目标

字符串排序；泛型实例的浮点/Char 参数 lowering；多 bound。

## 验收

- `range_project_cli` 的 `comparable_bound` 3 项：整数类型实参原生运行（`isBefore`、`ordered`、`List<T>` 上计数）；`Char`/浮点类型实参通过 `kovenc check`；value class、`Boolean` 类型实参报 L0161，`T : Equatable` 上用 `<` 报 L0085。

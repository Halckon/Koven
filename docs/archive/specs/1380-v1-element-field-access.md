# SPEC-1380：容器元素字段的日常读写

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `f(xs[i].id)`、`xs[i].name == "a"`、`xs[i].n = 5` 时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `48a63c396` |
| 所属 Phase | 2–4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 10](../../guide/10-ownership-borrowing-drop.md)、[Guide 12](../../guide/12-collections-destructuring.md)；不改语言语义 |

## 目标与边界

- `f(xs[i].id)`：可复制字段可以按借用或按值传参。原先的 L0164（SPEC-0961）是实现缺口，不是 Guide 禁令。
- MoveOnly 字段就地借用，不移出元素：插值、`==`、`+`、`.length`、`.size`、`.getOrNull(i)`、`.clone()`、借用实参，以及借用 `this` 的方法 receiver（`xs[i].cell.show()`）。
- `xs[i].f = v` 与 `xs[i].f op= v`：可变容器中 `var` 字段就地写入，旧值恰好析构一次。`inout` 形参、判空后的可空容器、`this.xs[i].f`、普通 class 的多层字段与 `value class` 元素的直接字段都可用。
- 嵌套下标 `xs[i][j].f` 可以读写。

所有权按**整个元素**登记借用与判断冲突，字段路径由后端从表达式重新投影，place 模型不变。写入的求值顺序为：容器与下标（每个下标求值后立即检查边界）→ 右侧 → 独占访问并替换 → 旧值析构。复合赋值在右侧求值前取得旧值，下标只求值一次。

### 对 Guide 留白的保守取舍

- 只有 `xs[i] = v` 在 Guide 12 中明写「右侧之后才检查边界」，字段写入不套用这个例外。右侧求值期间元素保持借用，右侧改动或移走**同一容器**报 L0135。
- `List` 元素字段写入报 L0134；从元素移出 MoveOnly 字段沿用 L0136。

### 显式边界（未纳入本片）

前两条已由 [SPEC-1574](1574-v1-element-inner-containers.md) 接通，`replace` 与 `swap` 除外。

- 元素字段作 `inout` 实参（`f(&xs[i].n)`、`replace`、`swap`）或 `inout` 方法 receiver 仍报 L0164。
- 元素字段中的容器再取下标（`xs[i].items[j]`）、遍历或改写仍不支持。
- 元素字段中的 `Rc`、函数值与枚举：`xs[i].rc.value`、`xs[i].f(3)`、`when (xs[i].e)`，以及 `xs[i].opt ?: v` 仍不支持。
- 临时容器的元素字段、含跳转的下标读取仍暂缓；`borrow val c = xs[i].name` 仍拒绝。
- 只在部分分支移走容器的条件析构属于 E2，不在本片。

## 验收

- `native_cli element_fields`（4 例）：实参、只读借用、写入的输出与析构次序，以及 List 写入、`val` 字段、移出、遍历或借用期间写入、右侧改动同一容器、`inout` 实参、越界中止。
- 离线内核影子投影与前端一致：MoveOnly 元素字段的借用、比较与插值、直接具名容器的元素字段写入，按整个元素判定。`h.xs[i].f = v`、`xs[i][j].f = v`、`List` 元素写入、字段借用期间对其他元素的独占访问、下标改动容器后借用字段，以及移出元素字段，明确报范围外。由 `phase2_replay` 的 `general_element_access::fields` 固定。
- 原先断言「元素字段传参 / 借用 receiver 报 L0164」「List 元素字段写入暂缓」的用例改为现行结果。

# SPEC-1389：`when` 分支条件中的 Map 键与 Range 值

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `when (k) { in m -> … }` 的键类型或 `in range` 的端点检查时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | [SPEC-0981](0981-when-sequential-container-in.md) |
| 所属 Phase | 2–4 |
| 路线图 | [S3](../../roadmap/by-stage.md) |
| 规范 | [Guide 06](../../guide/06-blocks-control-flow.md)、[Guide 12](../../guide/12-collections-destructuring.md)；不改语言语义 |

SPEC-0981 的裁定 Q7 把这两项另开一片。复测发现 Copyable 键的 Map、Range 变量、调用结果与字段已经可用，本片只补其余缺口。

## 目标与边界

- String 键的 Map：主体可以是自有局部、`own` / Borrow 形参、闭包捕获或临时值，可以有多个条件，也可以与等值条件混用。主体只被借用，借用跨越全部条件；临时 Map 在自身判定后析构。原先只支持「两个 Borrow 形参、单一条件加 `else`」。
- 非空主体可以查找可空键：`when (3) { in m }`，`m: Map<Int?, V>`。
- 判空后的 Map，以及值类型仍是类型参数的 Map（`Map<Int, V>`）可作右侧。
- Range 的端点类型必须等于主体类型，否则报 L0107（primary 为 `in` / `!in`，label 指向主体）。原先只核对 `Int` 与 `Long` 互配，`Double`、`String`、`Boolean` 等主体能通过 `check`，到原生生成才失败。
- 可空的 Range 与 Map 不自动解包，进入最终准入 L0165，与二元形态一致。

### 显式边界（未纳入本片）

- `in h.m`（Map 字段）与键类型为类型参数的 Map 仍未支持；`inout` 形参的 Map 只支持二元 `k in m`。
- 键类型的准入由 [Guide 12](../../guide/12-collections-destructuring.md) 与 `Map` 类型本身决定，本片不放宽。
- 右侧不可 `in` 时的 L0165 改为用户诊断仍未安排，应与二元形态一起做。

## 验收

- `native_cli when_map_range_membership`（4 例）：String 键的求值顺序与主体可用性；带资源值的临时 Map 的析构次序；可空键、判空 Map 与泛型值类型；Range 变量、调用结果、字段与 `Int?` 主体。
- `type_when_sequential_membership::range_and_map_operands_are_checked_against_the_subject`：L0107 与 L0165 的位置。
- `map_when_membership`：原先断言「自有 String 键不登记、所有权暂缓」的用例改为现行结果；两个 Borrow 形参的专用凭据仍只授予原形状。

## 本地实测

与 SPEC-0981 一起运行，结果见[其账本](0981-when-sequential-container-in.md#本地实测)。

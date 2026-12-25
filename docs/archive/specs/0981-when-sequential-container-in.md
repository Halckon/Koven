# SPEC-0981：`when` 分支条件中的顺序容器 `in` / `!in`

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `when (x) { in xs -> … }` 的定型、惰性求值与临时容器析构时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `ccef65379`（`feature/v1-batch27`） |
| 所属 Phase | 2–4 |
| 路线图 | [S3](../../roadmap/by-stage.md) |
| 规范 | [Guide 06](../../guide/06-blocks-control-flow.md)、[Guide 12](../../guide/12-collections-destructuring.md)；条文待并入 v0.101，见[规范文字](#规范文字) |
| 前置 | [SPEC-0973](0973-sequential-container-membership.md) |

## 裁定（2026-12-16，Q1–Q8 全按 a）

| # | 结论 |
|---|---|
| Q1 | subject 不随元素类型重新定型：`when (1) { in listOf(1L) }` 报 L0107 |
| Q2 | subject 不可赋给 `T` 报 L0107，primary 为 `c`，label 指向 subject |
| Q3 | 惰性顺序只写进顺序容器条件，不改写成全部 `when` 条件的一般规则 |
| Q4 | 可空与 enum subject 不特殊处理：`Int?` 只匹配元素可空的容器 |
| Q5 | 已穷尽后再写 `in` 条件不报 L0110 |
| Q6 | 右侧不可 `in`（`in 5`、`in "abc"`）进入最终准入 L0165，与二元形态一致，不新增诊断 |
| Q7 | `when` 中的 Map 与 Range 值另开 [SPEC-1389](1389-when-map-range-membership.md) |
| Q8 | 实施前保持 approved；完成后直接归档 |

## 实现

- 类型阶段为每个条件登记独立描述符（条件位置、subject、容器、元素类型、可信 `containsElement` 声明、是否取反）。它不是源码调用，不进入 `calls()`，也不受用户同名声明影响。
- 所有权阶段与 Map 条件共用同一判定步骤：容器就地借用，临时容器或最后一次使用的具名容器在本条件的 `WhenComparisonCompleted` 清理。String / String? 主体的析构规划新增「成员判定」候选，主体借用跨越全部条件。
- 后端按「调用方实例 + 容器表达式」规划比较函数实例，以 `(容器借用, 主体借用)` 调用，按结果分支；`!in` 交换出边。不新增 SSA 操作。

### 显式边界（未纳入本片）

- 就地产生的视图（`in xs.drop(1)`）仍报 L0164：视图临时值的来源只对调用实参与迭代有证明（E3 的来源凭据）。具名 `View` 形参可用。二元 `x in xs.drop(1)` 不受影响。
- 同一函数内有 `borrow val v = xs.drop(1)` 时，带 subject 的 `when` 本就不能生成原生代码，与条件形态无关（`2 -> …` 同样失败）。
- 主体为 MoveOnly 的泛型 `T`（如 `T = String`）、`String` 字段（`when (h.name)`）或 MoveOnly 对象时，`when` 等值条件同样未支持，本片不单独放开。`T` 实例化为 Copyable 类型时可用。
- 容器元素作右侧（`in rows[0]`）仍报 L0136；二元 `x in rows[0]` 可用。
- 临时父对象的容器字段（`in make().xs`）未支持；二元形态同样失败。

## 规范文字

以下是待并入 v0.101 的最终文字，已由单独提交写入 Guide 正文；版本切换与快照归档由 SPEC-1381 的启用提交负责。

- Guide 06「`when` 条件、覆盖域与重复」：`in` / `!in` 的检查范围加上「顺序容器包含性（v0.101）」。
- Guide 06 新增小节「`when` 分支中的顺序容器包含性」：定型、求值、借用与析构、覆盖与重复四条，以及 subjectless 形态的 L0107 不变。
- Guide 12「顺序容器包含性」末段改为：「本节定义二元表达式形态；subjectful `when` 分支条件中的顺序容器 `in` / `!in`（v0.101）沿用本节比较合同，其定型、求值顺序、借用与覆盖差异见 `when` 分支中的顺序容器包含性。」

## 验收

- `native_cli when_sequential_membership`：6 例。四种容器的命中、未命中与取反，`View` 范围与 `NaN`；可空、enum 与值类主体；惰性顺序与 `return` 提前退出；String 主体与具名容器判定后仍可用；资源对象只析构一次；字段、`inout`、收窄容器与泛型主体。
- `type_when_sequential_membership`：9 例。登记的声明与 receiver 构造器一致且不产生源码调用；L0161、L0107、L0084、L0165 的位置与 label；L0111 与不报 L0110；临时容器恰好在自身条件的判定完成点析构一次；主体借用期间移走或独占它报 L0135。其中 Range / Map 一例属于 SPEC-1389。

## 本地实测

macOS arm64，LLVM 21.1.8；与 SPEC-1389 一起运行，只选相关用例，其余交给 PR 的 CI。

| 检查 | 结果 |
|---|---|
| `lang-frontend` 定向：新增测试、`map_when_membership`、`type_sequential_membership`；lib 与 `multifile_ownership_checking` 的 `when` 用例 | 19 过；61 过，0 败 |
| `lang-cli` 定向：`native_cli` 的 `when`、Map / 顺序容器包含性、整数 Range 用例 | 153 过；2 例因测试程序写法失败，修正后（其中一例删去本片不支持的元素右侧）连同新增 10 例复跑通过 |
| `lang-codegen` 定向：`map_when_membership`、`map_condition` | 19 过，0 败 |
| 17 个探针程序：覆盖已释放内存后的输出、`leaks` | 输出不变，0 泄漏 |
| 三个 crate 的 clippy（`--all-targets -D warnings`） | 通过 |

编译器目前只产生一档未优化的目标代码，没有另一档输出可以对照。

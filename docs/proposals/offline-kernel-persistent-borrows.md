# 离线所有权内核的跨语句借用

> **性质**：非规范离线工程候选 · **状态**：未启用 · **读取时机**：扩展离线所有权内核或其 Phase 2 通用投影，使之覆盖借用返回、借用局部或借用式 `for` 时 · **唯一真源**：本页维护离线内核跨语句借用的输入模型、终止规则依据和分阶段验收；语义仍以 Guide 为准

本提案面向[离线所有权内核](offline-kernel-development-plan.md)（`scripts/loan_kernel/rust`）及其 Phase 2 通用投影（`scripts/loan_kernel/phase2_replay/tests/general_input`）。生产接入仍按 [J30](evolution-08-compiler-ir-escape-simd-selfhost.md#24-决断) 单独裁决，本提案不改变生产路径，也不改变 [Guide](../guide/README.md) 的任何规则。

## 背景

通用投影的三个切片之后，可与前端对照的函数为 629 个（26.7%），结论不一致为 0。剩余范围外原因中，前三类都与跨语句借用有关：

| 原因 | 函数数 | Guide 依据 |
|---|---:|---|
| 借用返回函数（`: borrow U from p`） | 144 | [Guide 10 普通借用结果](../guide/10-ownership-borrowing-drop.md#普通借用结果与显式局部绑定) |
| 移动专属元素的 `for` 绑定 | 139 | [Guide 12 §37](../guide/12-collections-destructuring.md#借用式顺序容器迭代-provider) |
| 借用局部（`borrow val x = ...`） | 72 | Guide 10 普通借用结果 |

内核现有的 loan 只存在于一次同步调用之内（`src/ownership/loan.rs`）。`return_origin` 与 `field_reborrow` 只覆盖一层具名包装和一级字段等固定形状，不是通用机制。后两类原因需要内核表达“在若干语句之间持有、到某处才结束”的 shared loan；第一类只需要投影层的扩展。

## 目标与非目标

**目标。** 给内核增加跨语句的 shared loan，在测试宿主内把上述三类函数投影进来，并按现有做法与前端逐函数对照：结论一致，双方拒绝时主诊断区间一致。

**非目标。**

- 不实现 exclusive 的跨语句借用。Guide 禁止 `borrow var`、inout 局部，以及字段、集合、全局中存储借用。
- 不实现条件借用、借用返回的调用方延续证明（L0162/L0163 的来源合法性仍由前端判定），也不实现前端以 L0164 拒绝的受限路径。
- 不改动生产编译器，不改变 `return_origin`、`field_reborrow` 等已有专用入口的行为。

## 前端实测的终止规则

Guide 10 规定借用局部在“最后使用后的显式终止边或局部作用域退出”时结束，并要求受限 last-use 只在全部未来使用可证明时生效。前端的实现在 `crates/lang-frontend/src/ownership_checking/borrow_last_use.rs`：

- **直线块**：借用局部所在块的每条语句都满足前端的直线条件，包括借用声明之前的语句。这时借用局部在“最后一次使用它的语句”之后结束。由另一借用局部派生的借用存活期间，父借用局部同样保持。前端的直线条件（`expression_uses` 与 `build_with_closed_control`）大致是：语句为表达式语句、局部声明，或满足类型条件（可达、initializer 类型等于拆分源类型、falls through）的普通解构；表达式由名字、字面量、`this`、`super` 成员、括号、类型测试、前缀运算、`!!`、字符串插值、非短路二元运算、可复制且 falls through 的 `?:`、无 receiver 的 callable reference、捕获集被证明独立的 lambda、赋值、非 `?.` 成员、调用与下标组成。
- **其余情形**：块中只要有一条语句不满足，例如含 `if`、`when`、循环、`return`、`&&`、`||` 或不透明的 lambda，整块保守处理，借用局部持有到所在作用域退出。外层块的借用局部在内层块中也不提前结束。
- 实现另有几条例外（`closed_if`、`closed_for`、具名配对与别名），只在没有继承借用时生效。

我在仓库外写了探针，交给固定前端（`analyze_basic_unit_ownership`）判定，复审又补了一批。下表中 `R` 是普通 class，`view(h): borrow R from h`，`look` 取 Borrow，`take` 取 Value，括号内为主区间文本。

| 例 | 形状 | 前端 |
|---|---|---|
| b1 | `borrow val x = view(h)`；`look(x)`；`val g = h` | 接受 |
| b2 | 借用后先 `val g = h`，再 `look(x)` | L0135（`h`） |
| b3 | `var h`；借用、`look(x)` 之后 `h = H(...)` | 接受 |
| c3 | `borrow val y = x`；`look(y)`；`val g = h` | 接受 |
| c4 | `borrow val y = x`；`val g = h`；`look(y)` | L0135（`h`） |
| p_n1 | 借用后 `if (c) { look(x) }`；`val g = h` | L0135（`h`） |
| p_s4 | `if` 两臂都 `look(x)`；之后 `val g = h` | L0135（`h`） |
| p_t2 | 借用后 `look(x)`；`if (c) { val g = h }` | L0135（`h`） |
| c1 | 借用后 `if (c) { look(x) } else { val g = h }` | L0135（`h`） |
| p_n6 | `if (c) { borrow val x = view(h); look(x) }`；`val g = h` | 接受 |
| c7、c8 | 循环体内声明借用局部 | L0164 |
| f1 | `for (r in l) { look(r) }` 之后 `val m = l` | 接受 |
| f2 | 循环体内 `val m = l` | L0135（`l`） |
| f3 | 循环体内 `take(r)` | L0133（`r`） |
| f4 | 循环体内 `take(k)`，`k` 在循环外 | L0131（`k`） |
| c6 | 循环体内 `keep(l); return` | L0135（`l`） |
| r1 | 借用返回函数返回局部 owner | L0162（`local`） |
| r2、r3 | 函数体内先移动局部再返回 `h.r`；表达式体 `= view(h)` | 接受 |
| p_q1 | `fun f(a: H, b: H): borrow R from a = b.r` | L0162（`b.r`） |
| p_q3 | 包装调用把 `from` 对应到另一个实参 | L0162（`v2(a, b)`） |
| p_q4 | 返回借用局部 | L0162（`x`） |
| p_q5 | `inout h` 来源，先 `h = H(...)` 再 `return h.r` | L0164（`borrow`） |

p_n1、p_s4、p_t2 说明，非直线块里即使最后使用已经过去，借用仍然有效。按 CFG liveness 或“最后使用所在的顶层语句”结束，都会在这些例子上静默接受前端拒绝的程序。

`for` 的 source loan 覆盖整个循环体和回边，在正常耗尽、`break` 或 `return` 的清理时结束，并且晚于 `return` 表达式的求值（c6），与 Guide 12 §37.3 一致。

## 内核模型

### 新增输入

- 局部增加借用种类：借用局部不拥有值，不进入可用性表与析构计划。
- `Op::BorrowOpen { borrow, source }`：建立借用局部 `borrow`，来源实参 `source` 可以是跟踪的 owned 局部，也可以是另一个借用局部；后者折算为同一个根。来源必须可用，否则沿用 `LOAN_UNAVAILABLE`。
- `Op::BorrowClose(borrow)`：结束该借用局部对根的持有。
- `Op::BorrowRebind { borrow, source }`：换绑只读游标（[SPEC-1381](../archive/specs/1381-readonly-borrow-var-cursor.md)，Guide v0.101 启用）。游标须以整根共享开启且确定持有；来源折算到根后须与开启时同根，否则报 `BORROW_ROOT`。持有表不变。

已有输入不含这些 op 时，行为与现在完全相同。

### 状态与检查

状态增加一张持有表：每个借用局部为 `Held`、`Free` 或 `Maybe`，合流与可用性表相同。

- **冲突。** 某根上存在 `Held` 或 `Maybe` 的借用局部时，对该根的 `Move`、`Transfer`、`ReplaceFrom`、`ReplaceFresh`、Own 或 Inout 实参、`StorageDead` 一律报告 `LOAN_CONFLICT`。按 Guide 10 的冲突矩阵，主区间是冲突访问，`BorrowOpen` 的区间作为 label，与现有调用内冲突的形式相同。Shared 实参与共享读取不冲突。
- **使用。** 借用局部只能作为 Shared 实参或新借用的来源。作为 Own 或 Inout 实参时报告 `BORROW_MOVE`（对应 f3 的 L0133）。
- **防宿主错误。** 在 `Free` 或 `Maybe` 状态下使用借用局部、重复开启或在未开启时关闭，均为 `Invalid`。

### 终止点由宿主放置

内核不推断终止点，只校验宿主给出的开闭序列，并据此检查冲突。宿主按下面的规则放置 `BorrowClose`：

1. 借用局部所在块被宿主判定为直线块时，在最后一次使用它的语句之后关闭；派生借用存活期间不关闭父借用局部。
2. 其余情况，在所在作用域的每个出口关闭（正常结束、`break`、`return`，`return` 时在返回值交付之后）。

宿主判定的直线块必须是前端直线块的子集。判定过宽会提前关闭，导致静默接受；判定过窄只会推迟关闭，使内核更严格，在对照中表现为 `kernel_only_reject`，是可见的。所以宿主使用前端清单的真子集作为白名单：语句只承认表达式语句与局部声明；表达式只承认名字、字面量、`this`、括号、前缀运算、`!!`、类型测试、字符串插值、非短路二元运算、赋值、非 `?.` 成员、调用与下标。解构、`?:`、lambda、callable reference 以及上一节的全部例外首轮一律不承认，按作用域退出关闭。提前关闭本身无法由内核发现：后续冲突访问不是对借用局部的使用，不会触发 `Invalid`。这一点只能由 p_n1、p_s4、p_t2 这类反例回归和变异检查守住。

另一种做法是让内核按 liveness 自行计算终止点。p_n1、p_t2 说明它与前端不一致，会静默接受。保留正向数据流还有一个好处：持有表与可用性表同构，工作表终止的论证（形式化提案的 T2）只需把槽数 S 换成槽数加借用局部数。

### `for` 的投影

- 循环开始前，宿主为 source 建立隐藏借用局部并 `BorrowOpen`。在每个出口关闭它：正常耗尽、`break`、`return`（在返回值交付之后）。这对应 Guide 的 `AcquireProvider` 与 `FinishProvider`。
- 每轮的元素绑定是以 source 为来源的借用局部。宿主在本轮体内局部清理之后、`continue` 或回边之前关闭它。
- temporary source 由隐藏 owner 承接，按 Guide 延寿到 provider 结束。首个阶段只接受具名 owned 局部、Borrow 形参与 temporary source，其余来源报告范围外。

## 分阶段与验收

| 阶段 | 内容 | 内核改动 | 原因上限 |
|---|---|---|---|
| P1 | 借用返回函数体：返回值必须是根恰为 `from` 所指 Borrow 形参或 `this` 的稳定 place，或把该来源交给被调函数 `from` 位置的借用调用；投影为对来源的共享读取。Inout 来源、返回借用局部或其他形参、`own` 来源均报告范围外（p_q1–p_q5） | 无 | 144 |
| P2 | `BorrowOpen`、`BorrowClose`、持有表与冲突检查；投影 `borrow val` | 有 | 72 |
| P3 | 借用式 `for`：隐藏 provider 借用与元素借用；Map 的 `(key, value)` 分量同样处理 | 复用 P2 | 139 |

上限是该原因下的函数数；实际增量取决于每个函数的其他原因。每个阶段的验收标准与前三个切片相同：

1. 先把本页表格中相应的探针写成与前端核对过的回归测试，再实现。P1 至少包含 r1–r3 与 p_q1–p_q5；P2 至少包含 b1–b3、c1–c4、p_n1、p_s4、p_t2、p_n6；P3 至少包含 f1–f4、c6。when、裸块和 `for` 内关闭顺序的探针在复审时未跑通，P2、P3 开工前须先补齐。
2. 语料对照：结论不一致为 0，panic 为 0，双方拒绝的主诊断区间全部相同，两次运行输出一致。
3. 对每条新规则做变异检查，变异后至少一个测试失败。
4. 每个阶段做新上下文复审。前三个切片的复审都找到了语料未暴露的“前端拒绝、内核接受”。
5. 内核与宿主门禁全绿，满足 1000 行尺寸护栏，`check_docs.py` 通过。`ownership.rs` 已有 933 行，持有表与冲突检查放在新的 `ownership/borrows.rs`。

## 与形式化验证线的衔接

持有表合流与可用性合流同构，T1、T2 的结论可以直接沿用。新增的可靠性性质是：内核接受时，每条具体路径上，冲突访问都不会发生在借用局部持有期间。它属于 T3 的扩展，交给[形式化验证线](offline-kernel-formal-verification.md)另行排期，不阻塞本提案的阶段。

## 已确认事项

2026-12-09 用户确认：

- 终止点由宿主放置、内核只校验开闭序列（见“终止点由宿主放置”），不采用内核按 liveness 自行推算。
- 按 P1 → P2 → P3 顺序开工；各阶段仍只在测试宿主内，不接入生产。

## 进展

- P1 已在测试宿主实现，结果与复审发现见[开发计划](offline-kernel-development-plan.md#跨语句借用-p1借用返回函数体)。复审另外发现投影把借用调用的结果当作新值，修正时把“普通函数中借用调用作 Borrow 实参”按来源根在外层调用期间的共享借用投影；它不跨语句，未改变本页 P2、P3 的设计。
- P2 已在内核与测试宿主实现，结果与差别见[开发计划](offline-kernel-development-plan.md#跨语句借用-p2借用局部)。
- P3 已在测试宿主实现，结果见[开发计划](offline-kernel-development-plan.md#跨语句借用-p3借用式-for)。元素借用未单独建模：source 借用已覆盖整个循环体，移动专属元素按借用值处理。

## 待决事项

- P2 的 `BORROW_MOVE` 是否单列诊断码，还是并入 `LOAN_CONFLICT`。对照只比较结论与主区间，两种做法都可行；单列更便于排查。
- Inout 形参作为借用来源（Guide 允许交付只读 reborrow，父权限在结果结束前受限）首轮是否纳入。它不在当前语料的主要形状中，建议放到 P2 之后按语料再定。

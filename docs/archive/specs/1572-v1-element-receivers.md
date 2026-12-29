# SPEC-1572：元素作接收者、收窄后的读取与可空候选

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对容器元素作 `inout` 接收者、同一字段容器的两个元素同时作实参、`String?` 主体收窄后的读取、Elvis 结果的字段、`when` 的可空与枚举候选、改写可空变量的闭包，或遍历判空容器时改写兄弟元素如何原生生成时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | [SPEC-1571](1571-v1-remaining-expressions.md) |
| 所属 Phase | 3–4 |
| 路线图 | [N04、N08](../../roadmap/by-stage.md) |
| 规范 | [Guide 04](../../guide/04-expressions-operators.md)、[Guide 06](../../guide/06-blocks-control-flow.md)、[Guide 07](../../guide/07-calls-lambdas-closures.md)、[Guide 12](../../guide/12-collections-destructuring.md)；不改语言语义 |

[SPEC-1571](1571-v1-remaining-expressions.md) 列出的剩余写法：`kovenc check` 通过，而 `kovenc build` 以 `UnsupportedNode` 失败。

## 范围

| 写法 | 原因 | 现在 |
|---|---|---|
| `g[1].hit(3)`、`k.g[1].hit(3)`，`hit` 为 `inout fun` | 接收者只认局部、字段与 `Box` | 容器为局部、字段链、`this` 或 `inout` 都可用，含遍历兄弟元素期间；下标先求值一次，实参就绪后才独占元素 |
| `two(&k.g[0], &k.g[1])`、`mix(&k.g[0], k.g[1])`、`k.g[0].take(k.g[1])` | 每个元素各自独占整个字段容器 | 一次调用只独占容器一次，各元素从这一借用再借出 |
| `k.g[0].label(k.name)` | 同上 | 自有局部只借到容器所在的字段，其他字段可同时借用 |
| `when (s) { …; else -> s.byteLength() }`、`else -> { val n = len(s); … }` | 收窄后的 `String` 只认直接作借用实参 | 分支内的任意读取，含嵌套 `when`、循环与 `inout String?` 主体 |
| `(o ?: V(4)).a`、`(o ?: V(4)).a + 1`、`while ((nx() ?: D(9)).a < 9)` | Elvis 只在少数位置准入 | 可作数值运算、比较、前缀运算与循环条件的操作数，也可读取值类的字段 |
| `when (i) { c -> … }`，`i: Int?`、`c: Int?` | 候选须与主体的非空类型相同 | 同为 `null` 或载荷相等即命中；可复制标量、值类与枚举相同 |
| `when (e) { other -> …; E.A(1) -> … }` | 枚举主体只收无载荷 case | 可复制枚举收任意同型或可空候选；MoveOnly 枚举也收无载荷 case |
| `ap({ c = (c ?: 1) + 1 })`，`c: Int?` | 直接传入的可写捕获只收标量 | 可空标量同样 |
| 判空后的 `g`：`for (x in g[0].xs) { g[1].n += x }` | 改写须整体取出载荷，与正借着的元素冲突 | 循环开始前取出一次，循环内绑定即非空容器，出口放回 |

另外两处原有错误一并改正：

- `listOf(…)[1].hit(3)` 与字段 `List` 的元素作 `inout` 接收者：`check` 误放行，现报 L0134（Guide 12：`List` 元素不可改写）；
- 判空容器先读后在普通循环内写元素字段（`println(g.size)` 之后 `for (i in …) { g[1].n += i }`）：原以 `InvalidModel` 失败，现可用。

SSA 验证器与所有权影子内核都没有放宽，Guide 没有改动。

## 决定

- **枚举候选**：Guide 06 规定普通条件按 `subject == condition` 检查，并把同一规则用于无载荷 case；带载荷 case 的构造器名称本身不是值，
  但构造表达式 `E.A(1)` 是普通值，因此允许，按判别值与载荷比较。无载荷 case 仍只比较判别值，不构造候选。
- **Elvis 位置**：左侧操作数最先求值；右侧操作数只在左侧能正常完成且结果可复制时放行，此时没有未决借用跨越 Elvis 的两条边。
- **取出载荷**：循环体内只经下标或成员使用该绑定时才取出。再次判空、整体传递或闭包捕获需要可空存储，报 `UnsupportedNode`。
  循环内离开函数的路径按绑定析构载荷，恰好一次。

`move { o ?: d }`（可复制标量）在基点已经可用；`ap({ … })` 与它是两个独立问题，失败的是可写捕获的类型。

## 仍不支持

- **元素字段中的容器**：`ps[1].xs.add(x)`、`ps[1].r.hit(3)`、`for (x in ps[0].xs[0])`（L0164），`ps[1].xs[0] = 1`（`deferred`）。
  Guide 12 不禁止，[SPEC-1380](1380-v1-element-field-access.md) 把它列为未纳入的边界。接通它需要登记“元素之内”的独占借用，
  而影子内核没有对应操作，另开 Spec 处理更合适；
- 判空后的 `inout` 可空容器原地改写：`fun f(inout g: MutableList<R>?) { if (g != null) { g.add(…) } }`（原有缺口）；
- 直接传入的可写闭包捕获 `String`、对象或枚举，以及该调用位于循环内：`for (…) { ap({ m = m + i }) }`（原有缺口）；
- MoveOnly 枚举的整体判等候选：`when (m) { other -> … }`；
- 两层以上字段链的元素接收者同时借用根的其他字段：`o.k.g[0].label(o.s)`；
- `(o ?: V(4)).a = 5`；两侧之一为带 `deinit` 的局部 `(o ?: d).a`，属“只在一条路径上移走”；
- [SPEC-1571](1571-v1-remaining-expressions.md) 所列的 `own` 函数形参、绑定到局部的 mutating closure、只在一条路径上移走的资源，以及循环体内整体使用根对象。

前端按规则拒绝、本片不变：`g[1].hit(g[1].n)` 与重叠或下标未知的两个元素（L0135）；从借用形参或字段移出 MoveOnly 值的
`(o ?: V(4)).a`（L0133、L0132）；字段主体 `when (c.s) { …; else -> c.s.byteLength() }` 不收窄（L0165）。

## 验收

`native_cli element_receivers`（10 例）均跑单文件与项目两个入口：用 `deinit` 输出核对析构次序，用带输出的下标、候选与操作数核对只求值一次，
含 `return`、`break`、`continue`，以及仍须拒绝的写法；十四层嵌套的 Elvis 与 `when` 候选另设时限。

以下旧断言随能力改变：

- `remaining_expressions::unsupported_neighbours_fail_without_output` 移去两例：`mix(&a.g[0], a.g[1])` 与遍历判空容器的元素时改写兄弟元素，
  二者现已可用，由新用例核对输出；
- `enum_tag_slice_does_not_claim_general_payload_or_move_only_equality` 原先断言枚举的变量候选、`Flag.On(1)` 与 MoveOnly 枚举的无载荷 case
  返回 `UnsupportedNode`，改名为 `enum_candidates_compare_values_except_whole_move_only_owners`，断言三者通过完整 SSA 校验，另加 MoveOnly 整体判等仍被拒绝；
- `nullable_string_multi_arm_when_borrow_does_not_authorize_a_move` 原先断言 `else -> { read(x); consume(x) }`（`own x: String?`）不支持，
  改名为 `nullable_string_multi_arm_when_reads_then_moves_an_owned_subject` 并断言通过校验；重复移出与从借用移出仍由前端报 L0131、L0133。

## 本地实测

macOS arm64；只选相关用例，其余交给 PR 的 CI；Linux、`native_cli` 全量与 `frozen_project_routes` 未运行。

- `lang-codegen --lib`（`loan-observation-test-support`）：4634 通过，5 失败，152 忽略；失败的 5 条即 [SPEC-1569](1569-v1-adjacent-gaps.md) 所列，基点同样失败。
- `lang-frontend` 全部测试目标：5003 通过，1 失败，31 忽略；失败的 `result_rhs_complement_keeps_adjacent_rejections` 在基点同样失败。
  `phase2_replay` 971 例通过。
- `native_cli` 相关过滤 1074 例通过，忽略 5 例；`project_cli` 相关过滤 91 例通过，忽略 3 例；
  `borrow_cursor_cli` 与影子、所有权等 9 个 CLI 目标 108 例通过，忽略 2 例。
- 所有权影子门禁 `check_ownership_shadow.py`：2442 个函数一致，0 分歧。
- clippy、`cargo fmt --check`、`check_docs.py`、`check_known_limitations.py`、`check_rust_sizes.py` 通过。
- `leaks --atExit`：249 个程序均为 0 泄漏。
- 嵌套 16 层的元素接收者、收窄 `when`、遍历判空容器与连续的可写闭包、成对元素实参，检查、构建加运行 1.9–3.0 秒，4 层为 1.7–1.8 秒，未见指数增长。

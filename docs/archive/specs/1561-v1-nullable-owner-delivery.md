# SPEC-1561：自有 `V?` 的判空、移交与读取

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对临时 `V?` 作 `when` 主体、收窄后的 owner 由分支交付、Elvis 右侧移走局部，或临时对象的可空字段接 `?.size` 时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `bde96b0a6`（[SPEC-1560](1560-v1-single-nullable-layout.md) 之后） |
| 所属 Phase | 3–4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md)、[Guide 11](../../guide/11-copyability-layout-construction.md)；不改语言语义 |
| 布局依据 | [ADR-0017](../../adr/accepted/0017-nullable-handle-ssa-abi.md)、[ADR-0033](../../adr/accepted/0033-inline-nullable-representation.md) |

前端接受、原生生成拒绝的自有 `V?` 写法。没有放宽 SSA 验证器，也没有新增 SSA 操作。

## 交付

| 写法 | 原因与改法 |
|---|---|
| `when (g(1)) { null -> …; else -> … }`、`when (m.remove(1)) { … }`，`V` 为值类、String、Map、顺序容器；结果可为任意存储类型 | 准入只列了 class、枚举、`Box`、`Rc`。临时主体没有名字，分支里只读存在位，载荷类型不影响生成；现在凡能作非空视图的载荷都准入。载荷仍在前端安排的位置析构一次 |
| Copyable 枚举作值的 `m.remove(k)` | 准入列表漏项 |
| `class H(val w: G<Int>?)`，`G` 为泛型 class、值类或枚举；`class H<T>(…, val w: V?)`、`val w: C<T>?` | 可空名义字段另有一份更窄的规则，要求字段类型与外层都非泛型；改为与对应的非空字段同一条规则 |
| `val r = if (x != null) x else …`、`when (x) { null -> …; else -> x }`，可作初始化、实参、插值与返回值 | 尾值移出已收窄的 owner 原先只在结果类型等于函数返回类型时准入。构造端本来就支持，移走后整个绑定搬空，另一条边释放空包装 |
| 来自 `val x = m.remove(k)` 的 `x` 判空后借出、移走、作 Map 键或 `&` 字段实参 | SPEC-1560 统一布局后，按来源拒绝它的五处限制不再需要 |
| `nm(0) ?: d`，`d` 是自有局部或 `own` 形参；右侧也可以是已收窄的 `y` | 见下节 |
| `return when (k) { 0 -> nm(0) ?: "x"; … }`；初始化、赋值、实参、插值与拼接里的 `if`／`when` 分支同样可用 | 位置检查只在表达式函数体里进入分支 |
| `(a() ?: b()).xs?.size` | 位置检查没有把 `?.` 的接收者算作最先求值的来源 |
| `own` 形参上的 `x?.n`；借用的 MoveOnly 值类形参同样可用 | `own` 形参被当作借用形参检查 |
| `when (b) { null -> …; else -> b.value.n }`，`b: Box<V>?` 为借用形参或循环元素 | 旧的例外；`if` 判空早已支持这种借用 |
| `mk().xs?.size`，`xs` 为可空容器或 Map 字段；父对象可为 class、值类、构造、Elvis 或 `!!` 的结果 | 前端没有为父对象登记析构，原生生成因此拒绝；现在读完长度后析构整个父对象，与 `mk().p?.n` 相同 |

### Elvis 右侧的移交

Guide 09 规定左侧为空时“以其结果作为整体结果”，因此 MoveOnly 右侧是移交，不是读取。左侧为具名局部时前端一直这样检查；
左侧为调用等临时值时却按读取检查，于是 `kovenc check` 放过了三类不合法的程序：

| 程序 | 原先 | 现在 |
|---|---|---|
| `val r = nm(0) ?: d; println(d)` | 通过 | `L0131` |
| `fun p(s: String): Unit { println(nm(0) ?: s) }`，`s` 为借用形参 | 通过 | `L0133` |
| `q(0) ?: h.q`，`h.q` 为独占字段 | 通过 | `L0132` |

这些程序从未能生成原生代码，所以没有可运行的程序因此失效。它们与 `x ?: d`、`if (…) … else d` 现在得到相同诊断。
已知限制里的 `elvis-borrowed-string` 属于第二类：它不是待支持的写法，规范不允许从借用形参移出，绕行写法 `s.clone()` 就是正确写法。
Copyable 结果不变。两类结果仍按读取检查：含函数值的类型，来源由闭包规则跟踪；含类型参数的类型，代入后可能是 Copyable，
`fun getOr(fallback: T): T = this.v ?: fallback` 以 `Int` 代入时已可运行。后一类在 `T` 为独占类型时仍会通过 `check`，
由原生生成拒绝；要在前端区分，需要先决定泛型体内借用的 `T` 能否作结果，本片不定。

合法的移交由前端在未选中的边登记该局部的析构，两条边到达汇合时 owner 相同；构造端原有的核对保留。
所有权影子对照同步按移交投影，临时左侧加自有右侧从“范围外”变为实际对照。

## 仍不支持

| 写法 | 现象 |
|---|---|
| Elvis 右侧移走带 `deinit` 的局部（具名左侧同样）；泛型函数里的 `f() ?: b`，`b: T` | `UnsupportedNode`：前者的另一条边需要条件析构资源，属 E2/E3；后者现在由前端检查，见 [SPEC-1565](1565-v1-generic-value-results.md) |
| `when (x) { null -> P(9); else -> x }` 移走带 `deinit` 的具名 `x` | `check` 报 deferred codegen facts，同属 E2/E3；`if (x != null) x else P(9)` 可用 |
| 收窄后的 owner 直接作容器元素或构造实参：`listOf(x)` | `UnsupportedNode`，见 [SPEC-1334](1334-narrowed-nullable-moves.md) |
| `when { x == null -> …; else -> x }` 的结果不收窄为 `T` | 前端把结果推断为 `T?` |

## 验收

- `native_cli nullable_owner_delivery`（9 例，均跑单文件与项目两个入口）：上表各写法，核对输出与析构次序。
- `lang-frontend` `ownership_elvis_fallback_move`（3 例，两种项目布局）：移交后再读、循环内重复移交、借用与字段右侧的诊断，
  以及合法移交与 Copyable 右侧仍被接受。

## 本地实测

macOS arm64；只选相关用例，其余交给 PR 的 CI。

| 检查 | 结果 |
|---|---|
| `lang-frontend --lib` 与 17 个所有权/类型集成目标 | 1380 过、23 忽略；集成目标全过 |
| `lang-codegen --lib`（`loan-observation-test-support`） | 4616 过、143 忽略 |
| `native_cli` 可空、`when`、Elvis、Map、移交等过滤 | 937 过、3 败、5 忽略；3 败处理后，受影响的过滤重跑 233 过、1 忽略 |
| `conditional_ownership_cli` 相关过滤 | 2 过 |
| `lang-frontend`、`lang-codegen`、`lang-cli` 的 clippy（`-D warnings`） | 通过 |
| 仓库 864 个 `.ko` 的 `check` 新旧对照 | 输出全部相同 |
| 仓库 400 个带 `main` 的 `.ko` 构建并运行的新旧对照 | 326 个两边都可运行、74 个两边都拒绝，无差异 |
| `check_ownership_shadow.py` | 2444 个函数，2442 一致，0 分歧 |
| `check_known_limitations.py` | 剩余 15 条均复现 |

上述 3 败中，两例断言的是本片放开的拒绝，已改写；另一例暴露了泛型回退被误拒，已在前端改回按读取检查。
Linux 与其余集成目标未在本地运行。

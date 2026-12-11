# Koven v0.71 语言规范

> **性质**：规范性语言规范入口 · **状态**：current（v0.71） · **读取时机**：判断语言语义或实现授权时 · **唯一真源**：本索引导航的 15 个领域页面

<!-- current-guide: v0.71 -->

本规范定义 Koven v0.71。它不是教程，也不描述某项功能何时完成；当前实现事实见
[Architecture](../../../architecture/README.md)，未来设计见 [Proposals](../../../proposals/README.md)。
已分离的内部表示、算法与资源合同见 [Compiler Contracts](../../../compiler-specs/README.md)；
本 Guide 继续作为 Language Reference，语言语义、诊断与强制 Phase 权威不变。

实现查询请从[当前教程](../../../tutorials/README.md)、[Guide覆盖账本](../../../architecture/guide-conformance.md)
与[Spec索引](../../../specs/README.md)进入；它们不改变本Guide的规范承诺。
Spec归档或后继里程碑推进，只证明各自验收范围，不能视为所有规范功能已实现。

规则正文优先于示例。章节可以独立读取；遇到相邻概念时沿链接进入对应领域，不要顺序加载整套规范。

## 按任务读取

| 领域 | 页面 |
|---|---|
| Token、字面量、注释、词法恢复 | [词法](01-lexical.md) |
| 文件、作用域、package/import、跨文件名称 | [名称、文件与 Package](02-names-files-packages.md) |
| TypeRef、基础/名义类型、泛型、类型检查 | [类型与泛型](03-types-generics.md) |
| primary/postfix、优先级、运算符 | [表达式与运算符](04-expressions-operators.md) |
| 声明、函数签名、参数、返回类型 | [声明与 Callable](05-declarations-callables.md) |
| block、if、when、loop、jump | [Block 与控制流](06-blocks-control-flow.md) |
| 调用匹配、lambda、capture、overload trial | [调用、Lambda 与 Closure](07-calls-lambdas-closures.md) |
| class/value/interface/enum/object、成员与 receiver | [Class Family 与成员](08-class-family-members.md) |
| nullable、Nothing、Result、error、postfix `?` | [空安全与错误值](09-nullability-errors.md) |
| place、loan、move、drop、Transferable | [所有权、借用与析构](10-ownership-borrowing-drop.md) |
| Copyable、Box、布局、构造、结构移动 | [Copyable、布局与构造](11-copyability-layout-construction.md) |
| Array/List/MutableList、索引和解构 | [集合、索引与解构](12-collections-destructuring.md) |
| main/project、String、Rc、IO、并发和标准库 | [程序、Runtime 与标准库](13-program-runtime-standard-library.md) |
| 从语法形式定位唯一规则 | [语法索引](14-syntax-index.md) |
| 权威边界、Phase、门禁和明确非目标 | [一致性与实施边界](15-conformance-and-staging.md) |

## 版本与边界

- v0.71 继承 v0.70，`Thread<T>` 归为资源类型，未 join 的句柄在词法作用域结束时隐式 join；参见[启用账本](../../../archive/migrations/v0.71-enablement.md)。
- v0.70 继承 v0.69，唯一泛型候选的无参 lambda 实参以尾值参与类型实参推导；参见[启用账本](../../../archive/migrations/v0.70-enablement.md)。
- v0.69 继承 v0.68，`koven.text` 启用只经 `buildString` 取得的 `StringBuilder`；参见[启用账本](../../../archive/migrations/v0.69-enablement.md)。
- v0.68 继承 v0.67，`koven.text` 启用 `toCharArray(): Array<Char>`（元素为 Unicode scalar，返回独立复制的数组）。
  参见[启用账本](../../../archive/migrations/v0.68-enablement.md)。
- v0.67 继承 v0.66，`koven.text` 启用 `trim`/`trimStart`/`trimEnd`（空白集合同 Kotlin `Char.isWhitespace`，返回复制的新 String）。
  参见[启用账本](../../../archive/migrations/v0.67-enablement.md)。

- v0.66 继承 v0.65，Guide 03 泛型 bound 规则与值语义能力统一（可写 `Equatable`/`Hashable`/`Comparable`），登记 L0161。

- v0.65 继承 v0.64，受限线程 API 由标准 package `koven.concurrent` 显式 import 提供，不再称预声明。

- v0.64 继承 v0.63，Guide 07 的 `thread(task)` 参数类型统一为 `move () -> T`，与 Guide 13 一致。
  参见[启用账本](../../../archive/migrations/v0.64-enablement.md)。

- v0.63 继承 v0.62，同步 Box 访问面与 `is E.Case` 类型实参推断措辞，不新增能力。
  参见[启用账本](../../../archive/migrations/v0.63-enablement.md)。

- v0.62 继承 v0.61，`koven.text` 启用 `startsWith`/`endsWith`/`contains`、`indexOfBytes`（字节偏移）与 `parseInt`。
  参见[启用账本](../../../archive/migrations/v0.62-enablement.md)。

- v0.61 继承 v0.60，[整数字面量随对侧定型](03-types-generics.md#相容字面量与运算符)启用：算术、比较与相等运算中单侧整数字面量采用对侧已定型整数的类型。
  参见[启用账本](../../../archive/migrations/v0.61-enablement.md)。

- v0.60 继承 v0.59，[Char 码点](04-expressions-operators.md#整数-range-与显式整数转换)启用：`c.code` 总成功，`Char(code)` 对代理区与越界码点 Abort，`code.toCharOrNull()` 交付 null。
  参见[启用账本](../../../archive/migrations/v0.60-enablement.md)。

- v0.59 继承 v0.58，[Float/Double 与整数之间的显式转换](04-expressions-operators.md#整数-range-与显式整数转换)启用：浮点向零截断到 `Int`/`Long`/`UInt`/`ULong`（越界 Abort 或 OrNull），数值类型 `toFloat`/`toDouble` 就近偶数舍入。
  参见[启用账本](../../../archive/migrations/v0.59-enablement.md)。

- v0.58 继承 v0.57，[const val](05-declarations-callables.md#362-const-类型值与重新物化)接受 `Float`/`Double`。
  参见[启用账本](../../../archive/migrations/v0.58-enablement.md)。

- v0.57 继承 v0.56，[constructor 类型实参推导](11-copyability-layout-construction.md#类型实参与受控-expected-result-推导)先采用独立、完整的同 root expected type，再由 operand 推导。
  参见[启用账本](../../../archive/migrations/v0.57-enablement.md)。

- v0.56 继承 v0.55，启用[基础数学 `koven.math`](13-program-runtime-standard-library.md#基础数学-kovenmath)的取整、开方、绝对值与最值。
  参见[启用账本](../../../archive/migrations/v0.56-enablement.md)。

- v0.55 继承 v0.54，明确[无库缓冲的 stderr](13-program-runtime-standard-library.md#无库缓冲的-stderr)写入、刷新与错误合同。
  参见[启用账本](../../../archive/migrations/v0.55-enablement.md)。

- v0.54 继承 v0.53，明确 [`Float` 与 `Double` 的 Display 文本](03-types-generics.md#float-与-double-的-display-文本)，
  与 Kotlin/JVM 一致。参见[启用账本](../../../archive/migrations/v0.54-enablement.md)。

- v0.53 继承 v0.52，明确[无库缓冲的 stdout](13-program-runtime-standard-library.md#无库缓冲的-stdout)写入、刷新与错误合同。
  参见[启用账本](../../../archive/migrations/v0.53-enablement.md)。

- v0.52 继承 v0.51，启用指向唯一可见顶层普通函数的 [`::name`](07-calls-lambdas-closures.md#顶层函数引用)。
  参见[启用账本](../../../archive/migrations/v0.52-enablement.md)。

- v0.51 继承 v0.50，启用标准 [Pair](02-names-files-packages.md#标准-pair) 与中缀
  [`to`](04-expressions-operators.md#标准-pair-构造运算符)，并明确 [Path.join](13-program-runtime-standard-library.md#pathjoin-词法拼接)
  的公开错误形状与词法合同，见[启用账本](../../../archive/migrations/v0.51-enablement.md)。

- v0.50 继承 v0.49，明确顺序容器的 `getOrNull` 适用于 Copyable 元素。
  见 [顺序容器](12-collections-destructuring.md)和[启用账本](../../../archive/migrations/v0.50-enablement.md)。

- v0.49 继承 v0.48，明确成功类型不同的 `Result` 传播先转移原错误值，再构成目标 `Err`。
  规范入口见 [Result 传播](09-nullability-errors.md#resultt-e-与-postfix-)，
  [启用账本](../../../archive/migrations/v0.49-enablement.md)记录用户决议与前版保全。

- v0.48 完整继承 v0.47，明确 Map 中缀包含关系先求值左侧键，再求值右侧 Map。
  规范入口见 [Map 查询规则](12-collections-destructuring.md#map--mutablemap-键值容器所有权规范)，
  [启用账本](../../../archive/migrations/v0.48-enablement.md)记录用户决议与前版保全。

- v0.47 完整继承 v0.46，启用已批准的 UTF-8 字节文本、严格解析、同步文件／目录／标准流及
  String 长度上限与 checkedPlus；见 [本版边界](15-conformance-and-staging.md#v047-启用边界)。
  [启用账本](../../../archive/migrations/v0.47-enablement.md)保全旧版并记录全部决定；规范启用不等于实现完成。

- v0.46 完整继承并取代 v0.45，启用 v1 待决规则：错误模型与 abort 输出、`Result` 进入内建环境、
  顶层只接受 `const val`、`Equatable`/`Hashable`/`Display`、字符串插值、非逃逸闭包可变捕获、
  `companion { }`、按名解构、受限线程，并把 unsafe/FFI 草图移出正文；范围见
  [本版边界](15-conformance-and-staging.md#v046-启用边界)。[启用账本](../../../archive/migrations/v0.46-enablement.md)
  保全 v0.45 全文并记录用户授权。规范启用与各项实现分别记录。

- v0.45 完整继承并取代 v0.44，仅启用单文件 compilation-unit、import 与 root 规则，
  并要求两模式共同检查/代码生成与结果一致；范围见[本版边界](15-conformance-and-staging.md#v045-启用边界)。
  [启用账本](../../../archive/migrations/v0.45-enablement.md)保全 v0.44 全文并记录用户授权。
  规范启用与 [SPEC-0341](../../../specs/active/0341-shared-lowering-core.md) 的实现完成分别记录。

- v0.44 完整继承并取代 v0.43，启用类型/控制流与基础集合的封闭补全，范围见
  [本版边界](15-conformance-and-staging.md#v044-启用边界)；
  [启用账本](../../../archive/migrations/v0.44-enablement.md)记录授权、逐章取代与旧版完整保全。
  规范启用不证明对应实现或验收完成。


- 2026-10-08 用户批准 r3 小修后的 N1a 首片本地实施，并批准负数 Abort、超出 size 截边界。
  v0.43 完整继承并取代 v0.42，仅启用[单来源连续范围 carrier](12-collections-destructuring.md#n1a-单来源连续范围-carrier)
  的封闭类型、来源与交付合同；不启用 consume、通用 Clone 或 N1b。
  [启用账本](../../../archive/migrations/v0.43-enablement.md)保全 v0.42 完整 16 页和批准依据。
  未实现的类型/所有权/SSA/native 路径必须明确拒绝，规范启用不代表 SPEC-0289 已完成。

- 2026-10-07 12:24 UTC，用户明确批准普通借用返回、显式 `borrow val` 和受检查的不可逃逸作用域访问；
  v0.42 完整继承并取代 v0.41，仅启用[普通借用结果合同](10-ownership-borrowing-drop.md#普通借用结果与显式局部绑定)与
  [Map 确定借用及作用域访问](12-collections-destructuring.md#map--mutablemap-键值容器所有权规范)。
  [启用账本](../../../archive/migrations/v0.42-enablement.md)保全旧版完整 16 页及用户批准范围。
  规范启用不代表 SPEC-0288 已实现或验收完成。

- 2026-10-05 用户明确启用 v0.41，完整继承并取代 v0.40，仅澄清 ordinary Function expected
  上下文允许 move lambda literal；已定型 named Function 的 move 身份、参数 mode、捕获与
  所有权边界保持。唯一规则位于[类型与泛型](03-types-generics.md#expected-typelocal-与-lambda)，
  [迁移账本](../../../archive/migrations/v0.41-enablement.md)保全 v0.40 的完整 16 页。
  规范启用不代表 SPEC-0279 或所有运行时长度构造已经实现。

- 2026-10-01，本地整合的 v0.40 继承真实 v0.39，并启用用户批准的三项规则：调用点不写
  `borrow`、整数移位按位宽屏蔽位数、只读 `deinit` body 先于字段逆序析构。
  [一致性与实施边界](15-conformance-and-staging.md#v040-迁移与未完成边界)规定迁移和阶段验收；
  文档启用不表示对应编译器功能、PR CI 或 main 合并已完成。
- v0.39 已按用户批准先引入 `String.clone()`；其完整合同在本版本保留。所有 String literal
  仍是 MoveOnly、Transferable 的普通 String owner，const 资格保持；`Str` 与 `toString()` 继续延后。

- 2026-10-01 用户明确启用 v0.38：继承并取代 v0.37，实施批次 1 语法止血（块内换行敏感与
  分号语句分隔、修饰符上下文软关键字体系、具名中缀位运算与十六进制/二进制/下划线字面量、
  开放 `Box<enum>` 递归结构），并启动语义内核演进。
- 2026-09-19 用户明确启用 v0.37：完整继承并取代 v0.36，保留既有 grammar、nullable
  flow/extraction、所有权、Abort 与常量契约；新增借用式顺序迭代 provider。
- 首轮 native 明确包含 temporary source，及 owned named source、Borrow 参数；Inout/field
  source 的前端契约不代表首轮 native 已支持。
- 未获批准的条件借用结果、v2 interface value 及其他候选仍不得作为实现依据。
- 旧版规范和候选重基记录只在 [Archive](../../../archive/README.md) 中用于追溯。

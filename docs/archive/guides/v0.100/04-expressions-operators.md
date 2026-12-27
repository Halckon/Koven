# Koven v0.100：表达式与运算符

> **性质**：规范性语言规范 · **状态**：current（v0.100） · **读取时机**：实现或评审表达式 Parser、优先级和运算语义时 · **唯一真源**：本页

本页是现行 Koven v0.100 规范的一部分。规则正文优先于示例；未在本页定义的相邻概念通过链接转交给对应领域页面。

## 整数溢出与除零

- **v1 采用 checked 语义**：`+`、`-`、`*` 在结果超出目标类型可表示范围时触发 `error()`
  （abort），与[顺序容器](12-collections-destructuring.md)分配大小溢出的“溢出即终止进程”规则保持
  一致，不做静默环绕（wrapping）。
- **整数除法 `/` 和取余 `%` 在除数为零时同样触发 `error()`**；`Int.MIN_VALUE / -1`（结果超出
  可表示范围）按上一条溢出规则同样触发 `error()`。
- **浮点（`Float`/`Double`）不适用本节的 checked 语义**，按 IEEE 754 语义处理：除以零产生
  `Infinity`/`-Infinity`/`NaN`，不触发 `error()`，不视为程序错误。
- 编译器可以在证明操作数范围后，把 checked 检查优化为 as-if 等价的更快代码路径，但不能
  把它优化成静默环绕——这与[顺序容器](12-collections-destructuring.md)“编译器可以按 as-if 规则优化分配，但不能改变
  可观察语义”的原则一致。
- 无符号类型（`UByte`/`UShort`/`UInt`/`ULong`）的溢出同样按 checked 语义处理，不做隐式
  环绕。
- v1 不提供 wrapping / saturating 变体（如 Rust 的 `wrapping_add` / `saturating_add`）；如果
  后续证明性能敏感场景确实需要环绕语义作为显式操作，应作为标准库方法按需引入，不修改默认
  `+`/`-`/`*` 的 checked 语义。不 abort 的 checked 变体见下节。

### checked 运算变体

八种整数类型各提供编译器绑定的成员 `checkedPlus`、`checkedMinus`、`checkedTimes`、`checkedDiv`、
`checkedRem`，签名为 `fun T.checkedX(other: T): T?`：结果可表示时返回该值，溢出、除数为零或
`MIN_VALUE / -1` 时返回 `null`，不 abort。receiver 与实参从左到右各求值一次；两侧必须已定型为
同一整数类型，不隐式转换。默认运算符 `+ - * / %` 的语义不变。

具体 codegen 可以选择任何保持上述可观察结果的实现；后端策略不改变源语言规则。

## 整数具名位运算与移位

`and`、`or`、`xor`、`shl`、`shr`、`ushr` 的两个 operand 必须定型为同一整数类型，结果保持
该类型；不把右 operand 统一改成 `Int`，也不引入已定型整数之间的隐式转换。

- 设该整数类型宽度为 W（8、16、32 或 64）。`shl` / `shr` / `ushr` 只读取右 operand 的
  低 log2(W) 位作为有效位数，即按其位模式与 `W - 1` 相与。超界或负位数同样屏蔽，
  不因位数本身越界 abort；32 位 `Int` 的 `1 shl 32` 等于 `1`，`1 shl -1` 等同 `1 shl 31`。
- `shl` 左移后只保留结果类型宽度内的位，高位丢弃、低位补零；不套用 `+ - *` 的 checked
  溢出规则。`shr` 对有符号整数做符号扩展，对无符号整数补零；`ushr` 始终补零。
- 这是屏蔽位数与位级结果的规则，不改变表达式求值顺序、整数类型边界或 const-expression
  白名单；const 支持必须另按[关联常量规则](05-declarations-callables.md#封闭-const-expression-与求值失败)判断。

## Primary 表达式

```ebnf
standalone_expression = trivia*, expression, trivia*, EOF ;
expression            = assignment_expression ;

primary_expression = Identifier
                   | IntegerLiteral
                   | FloatLiteral
                   | CharLiteral
                   | "true" | "false" | "null" | "this"
                   | grouped_expression
                   | unbound_reference
                   | string_expression
                   | lambda_expression
                   | if_expression | when_expression | jump_expression
                   | super_expression ;

grouped_expression = "(", expression, ")" ;
unbound_reference  = "::", Identifier ;

string_expression  = StringStart,
                     { StringText | interpolation },
                     StringEnd ;
interpolation      = InterpolationStart,
                     expression,
                     InterpolationEnd ;
```

`Identifier` 指 lexer 的普通 identifier token，包含在普通标识符位置使用的软词拼写；硬关键字
和未来保留字不符合该终结符。Phase 1 的 primary **仅**包含上表项目。`lambda_expression` 见
[调用、lambda 与 closure 规则](07-calls-lambdas-closures.md)；control-flow primary 见
[block 与控制流规则](06-blocks-control-flow.md)。三类 primary 均进入同一 expression AST，不形成
互相覆盖的并行语法。

`object` 只存在于声明语法，不是 primary expression；v1 不接受匿名内部类或
`object { ... }` expression。lambda 只产生函数类型值，不能借此匿名实现多方法 interface。

独立入口必须在跳过首尾 trivia 后消费到唯一 EOF，不能以“已得到一个表达式”为由忽略后续
token。字符串插值递归调用同一表达式 parser，但以当前层的 `InterpolationEnd` 代替 EOF
作为 stop token；它不得吃掉结束插值的 `}`。嵌套的括号、索引、调用和字符串仍各自消费
自己的闭合 delimiter。

字符串插值 `"...${e}..."` 中每个 `e` 的类型必须满足
[`Display`](03-types-generics.md#值语义能力)，否则 L0085。各插值表达式从左到右各求值一次，以
Borrow 方式调用 `toString()`，与字面文本按顺序拼接成新的 owned `String`；插值产生的临时值
在整个字符串表达式结束后按既有规则析构。`println` 的参数仍为 `String`，输出数值写作
`println("${n}")`。

## Postfix、调用、索引与函数引用

```ebnf
postfix_expression  = primary_expression, { non_call_suffix },
                      [ call_suffix,
                        { chained_call_suffix
                        | non_call_suffix, { non_call_suffix }, call_suffix },
                        { non_call_suffix } ] ;

non_call_suffix     = ".", Identifier
                    | "?.", Identifier
                    | index_suffix
                    | "!!"
                    | "?"
                    | "::", Identifier ;

call_suffix         = chained_call_suffix
                    | trailing_lambda ;
chained_call_suffix = typed_call_suffix
                    | paren_call_suffix ;
paren_call_suffix   = "(", [ call_argument,
                             { ",", call_argument } ], ")", [ trailing_lambda ] ;
typed_call_suffix   = call_type_arguments, ( paren_call_suffix | trailing_lambda ) ;
trailing_lambda     = "{", lambda_body, "}" ;
call_type_arguments = "<", type_ref, { ",", type_ref }, ">" ;
index_suffix        = "[", expression, "]" ;
```

所有 suffix 同属最高优先级，从左到右逐个包裹 receiver；例如 `a!!.b(c)[i]::ref!!` 是一条
确定的左结合链，`!!` 与 `?` 均可重复。`.`、`?.` 和有 receiver 的 `::` 后必须是普通
`Identifier`，不能用硬关键字或 reserved-word token 冒充名称。无 receiver 的 `::name`
属于 primary，有 receiver 的 `value::name` 属于 postfix（注：v1 仅启用无 receiver 的顶层非泛型函数引用，有 receiver 的 `value::name` 与 `as`/`as?` 属于语法保留、Phase 2 拒绝）。尾随 lambda 遵循单一附着规则：四种合法调用形态（无括号 `f { ... }` / `f<T> { ... }`、带圆括号 `f(1) { ... }` / `f() { ... }`、成员调用 `r.f(1) { ... }` 与泛型圆括号 `f<T>() { ... }`）均有唯一推导（`f() {}` 只作为单次 `paren_call_suffix` 附着，不拆分为二次调用）；裸 `trailing_lambda` 不得直接跟在已有 call 之后，第二个尾随 `{ ... }` 结束 postfix 链并在独立表达式/声明等位置报 `L0013`（无圆括号形式须同行，带闭合 `(...)` 形式允许跨行；需要 `move` 捕获的闭包须写作圆括号内实参 `f(move { ... })`，见[尾 lambda 调用糖](07-calls-lambdas-closures.md#尾-lambda-调用糖)）。两类引用在此阶段只产生 AST，名称
解析、可见性与 callable 类型均属后续阶段，见[顶层函数引用](07-calls-lambdas-closures.md#顶层函数引用)。`e!!` 的既有语义不变，仍等价于 `e ?: error("null assertion failed")`（失败输出见
[Abort 输出合同](09-nullability-errors.md#abort-输出合同)）。`e?` 建立 `Propagate { value, question_span }`，
其 `Result<T, E>` 与最近 callable 约束见[空安全与错误值规则](09-nullability-errors.md)；Phase 1 不做类型或上下文拒绝。
Lexer 的 `?`、`?.`、`?:` 是三个最长匹配 token，parser 不拆分后两者。因而 `result?` 是
propagate，`result?.member` 是 safe member，`result ?: fallback` 是 Elvis；`result??` 是
两个左结合 propagate 节点，最终类型是否合法由 Phase 2 判断。传播后立即做普通成员访问时
统一写 `(result?).member`；不得用空白敏感的 token 重解释把 `result?.member` 当作传播。

`call_argument` 的完整产生式见[调用、lambda 与 closure 规则](07-calls-lambdas-closures.md)；basic call 与 typed call 复用同一实参语法，允许空
参数列表但不允许 trailing comma。命名 / 模式实参使用同一 typed argument 结构；显式分组的
`f((a = b))` 仍是位置 assignment expression。

索引后缀恰好包含一个表达式：不允许 `a[]`、`a[x, y]` 或 trailing comma。`arr[1..3]`
语法上是以 range 表达式为唯一 key 的普通索引；它不产生切片 AST，类型及 v2 切片边界见
[集合、索引与解构规则](12-collections-destructuring.md)。

## 运算符层级与结合性

从高到低的语法如下；实现可用 Pratt binding power，但优先级只允许在一个实现位置定义：

```ebnf
prefix_expression = ( "!" | "+" | "-" ), prefix_expression
                  | postfix_expression ;

cast_expression = prefix_expression,
                  { ( "as" | "as?" ), type_ref } ;

multiplicative_expression = cast_expression,
                            { ( "*" | "/" | "%" ), cast_expression } ;
additive_expression       = multiplicative_expression,
                            { ( "+" | "-" ), multiplicative_expression } ;

shift_expression          = additive_expression,
                            { ( "shl" | "shr" | "ushr" ), additive_expression } ;
bitwise_and_expression    = shift_expression,
                            { "and", shift_expression } ;
bitwise_xor_expression    = bitwise_and_expression,
                            { "xor", bitwise_and_expression } ;
bitwise_or_expression     = bitwise_xor_expression,
                            { "or", bitwise_xor_expression } ;

range_expression = bitwise_or_expression,
                   [ ( ".." | "..<" ), bitwise_or_expression ] ;
to_expression    = range_expression, { "to", range_expression } ;
elvis_expression = to_expression, [ "?:", elvis_expression ] ;

membership_expression = elvis_expression,
                        [ ( "in" | "!in" ), elvis_expression
                        | ( "is" | "!is" ), type_ref ] ;
comparison_expression = membership_expression,
                        [ ( "<" | ">" | "<=" | ">=" ),
                          membership_expression ] ;
equality_expression   = comparison_expression,
                        [ ( "==" | "!=" ), comparison_expression ] ;

and_expression = equality_expression, { "&&", equality_expression } ;
or_expression  = and_expression, { "||", and_expression } ;

assignment_expression = or_expression,
                        [ assignment_operator, assignment_expression ] ;
assignment_operator   = "=" | "+=" | "-=" | "*=" | "/=" | "%=" ;
```

对应的优先级与结合性为：

| 优先级 | 运算符 / 结构 | 结合性 |
|---|---|---|
| 1 | `.` `?.` `()` `[]` postfix `!!`、postfix `?`、bound `::name` | 左结合，可连续 |
| 2 | prefix `!` `-` `+` | 右结合 |
| 3 | `as` `as?` | 左结合 |
| 4 | `*` `/` `%` | 左结合 |
| 5 | `+` `-` | 左结合 |
| 6 | 移位软词 `shl` `shr` `ushr` | 左结合 |
| 7 | 按位与软词 `and` | 左结合 |
| 8 | 按位异或软词 `xor` | 左结合 |
| 9 | 按位或软词 `or` | 左结合 |
| 10 | `..` `..<` | 不结合 |
| 11 | 精确软词 `to` | 左结合 |
| 12 | `?:` | 右结合 |
| 13 | `in` `!in` `is` `!is` | 不结合 |
| 14 | `<` `>` `<=` `>=` | 不结合 |
| 15 | `==` `!=` | 不结合 |
| 16 | `&&` | 左结合 |
| 17 | `\|\|` | 左结合 |
| 18 | `=` `+=` `-=` `*=` `/=` `%=` | 右结合 |

v1 的中缀运算符集合精确封闭为 identifier 拼写 `to`，以及整数具名中缀位运算符 `shl`、`shr`、`ushr`、`and`、`xor`、`or`；不存在其他开放中缀运算符集合。
按位取反由整数类型上的内建/扩展方法 `x.inv()` 表达，不占用前缀符号。
`infix` 在表达式中只是普通标识符，不能触发中缀解析；其标准库声明上下文形态延后定义。

`in` / `!in` 的右侧是表达式；`is` / `!is` 的右侧必须是 `type_ref`。四者共享同一
non-associative 组，而不是共享同一种右操作数产生式。
Map 的 `in` / `!in` 先求值左侧键，再求值右侧 Map，规则见
[Map 查询](12-collections-destructuring.md#map--mutablemap-键值容器所有权规范)。
顺序容器（`Array`、`List`、`MutableList`、`View`）的 `in` / `!in`（v0.92）同样先左后右，规则见
[顺序容器包含性](12-collections-destructuring.md#顺序容器包含性)。

区间、成员 / 类型关系、比较、相等是四个**分别不结合**的组。每组在同一未分组表达式中
至多出现一次；同组任意第二个运算符都报告 non-associative chain，例如 `a < b <= c`、
`a in b is T`、`a == b != c` 和 `a..b..<c` 均非法。括号建立新的表达式边界，所以
`(a < b) < c` 在语法上合法；不同组之间仍按上表优先级正常组合。

assignment 是右结合表达式。parser 只建立 AST，不在 Phase 1 判断左侧是否为可赋值 place；
lhs 合法性由类型检查验证。调用参数对未加括号的 `Identifier = ...` 另有[调用参数规则](07-calls-lambdas-closures.md)的上下文
保留规则。

`own` / `borrow` / `inout` 不属于通用 prefix 层级；它们只在
[TypeRef 与函数类型语法](03-types-generics.md#typeref-与函数类型语法)、
[声明语法](05-declarations-callables.md#声明语法)和
[Receiver Grammar](08-class-family-members.md#receiver-grammar)明确给出的位置出现。`own`
只映射声明端 `Value`，不得据此接受调用点 `own expression`。调用实参
专用入口使用符号 `&` 表达 `Inout` 调用点标注，`inout` 不在调用
实参入口充当模式 marker。`borrow` 在表达式中是普通 Identifier，`borrow(x)` 是普通调用，
`f(borrow x)` 不合法；`&` 同样
不属于通用 prefix 层级，只在[调用、lambda 与 closure 规则](07-calls-lambdas-closures.md)给出的调用实参入口
合法，v1 不提供其他表达式位置的 `&` 用法，详见该节说明。无 trivia 相邻的 `++`、`--`、
`<<`、`>>` 和 `...` 必须由 parser 整体识别并报告
unsupported operator，不能把它们接受为两次 prefix / binary 或 range 加 dot。若组成字符间
有 trivia，则按各自独立合法 token 和本节普通语法处理，最终是否成立由该 token 序列决定。
这条组合检查只在**表达式运算符位置**生效；`type_ref` 递归解析时，相邻的两个 `>` 可以分别
关闭内外两层泛型实参，例如 `Outer<Inner<T>>` 必须合法，不能被误报为 shift 运算符。

`|`、`^`、`~`、`<<`、`>>` 没有现行位运算语义；`&` 也只在调用实参入口表示 `Inout`，
不是通用一元或二元运算符。Koven 使用具名中缀 `shl`、`shr`、`ushr`、`and`、`or`、`xor`；
位宽屏蔽及结果规则见本页上文。

## 标准 Pair 构造运算符

`left to right` 按源码顺序先求值 left，再求值 right，各求值一次，构造一个标准
[`Pair<A, B>`](02-names-files-packages.md#标准-pair)，两值依次初始化 first 与 second。
类型推导、操作数交付和提前退出清理沿用同一标准构造器的两实参规则。解析出的中缀
`to` 固定绑定标准构造器。该合同的公开入口是中缀表达式。

## 整数 Range 与显式整数转换

- `a..b` 与 `a..<b` 要求两个已定型端点同为 Int 或同为 Long，分别产生 IntRange 或
  LongRange；沿既有单侧字面量默认/期望定型（不含跨端点对侧定型），不隐式转换已定型数值。端点从左到右各求值一次。
  类型不匹配沿用 L0085。闭区间包含两端，半开区间不含右端；反向区间为空，相等端点时
  闭区间含一个值而半开区间为空。Range 不同于借用容器的 View，也不是切片下标。
- `x in range`、`x !in range` 要求 x 与 range 端点的整数类型相同，返回 Boolean；
  两个 operand 按源码顺序各求值一次，空区间的 in 为 false。既有 Map 包含性与顺序容器包含性不变。
- 同型 Range 的 `==`/`!=` 按升序元素序列比较；同型空区间彼此相等，`1..2` 与 `1..<3`
  相等。同一类型、同一元素序列的 Range 满足 `Hashable`（见[值语义能力](03-types-generics.md#值语义能力)），
  作为 `Map` 键时一致命中与覆盖。不同 Range 类型不隐式转换。此合同不要求逐元素比较，不固定哈希值、
  不公开哈希方法或内部布局，不允许使用同位宽闭区间 `MAX + 1` 或空区间端点归一计算溢出；也不发布排序、
  `first`/`last`/`step`/`size` 等 API。
- 八整数 builtin（Byte、Short、Int、Long、UByte、UShort、UInt、ULong）各提供零参成员
  `toByte()`、`toShort()`、`toInt()`、`toLong()`、`toUByte()`、`toUShort()`、`toUInt()`、
  `toULong()`，完整覆盖 8×8 包括同型 identity。receiver 求值一次，数学整数在目标类型
  闭值域内则返回目标类型值，否则沿既有 Abort 终止；先判断值域，不能先截断再判断。
  Int→Long、UInt→Long 总可表示，负 Int→ULong 仍失败，ULong→Long 上半值域失败。
- 转换成员是编译器绑定身份，不是一般用户扩展、接口或重载授权。沿用普通调用匹配与
  诊断，不隐式调用转换；Boolean、String、nullable 不因此获得转换，Char 只有下述码点拼写。整数之间不启用截断或
  常量求值；同名风格不意味着 Kotlin 的整数截断语义。
- 浮点与整数之间（v0.59）：`Float`/`Double` 提供 `toInt()`、`toLong()`、`toUInt()`、`toULong()`，
  先向零截断，截断后的数学值在目标闭值域内则返回，NaN、正负无穷或越界沿 checked 转换 Abort；
  对应 `toXxxOrNull()` 只把 Abort 换成 `null`。`-0.0` 截断为 `0`，`toUInt()` 接受 `(-1, 0]`。
  浮点不提供 `toByte()`/`toShort()`、`inv()` 或 checked 算术成员。
- 八整数 builtin 与 `Float`/`Double` 各提供 `toFloat()`、`toDouble()`，按 IEEE 754 就近偶数舍入
  得到目标浮点值（`Float`→`Double` 精确，同型为 identity），从不失败，因此没有对应的 OrNull 成员。
  receiver 求值一次；常量初始化器中的转换调用仍是 L0156。
- Char 码点（v0.60）：`c.code: Int` 返回 Unicode 标量值，从不失败；`Char(code: Int)` 在 `code` 为
  Unicode 标量值（`0..0x10FFFF` 且不在代理区 `0xD800..0xDFFF`）时返回对应 `Char`，否则沿 checked 转换
  Abort（目标名 `Char`）；`code.toCharOrNull(): Char?` 只把 Abort 换成 `null`，receiver 必须是 `Int`。
  `Char(...)` 只接受一个普通 `Int` 实参，不是一般构造授权；`Char.toInt()`、`Int.toChar()` 与其他
  receiver 的 `toCharOrNull()` 不启用（L0080）。常量初始化器中的码点转换仍是 L0156。
- 64 个转换各有不 abort 的 `toXxxOrNull(): Xxx?`（如 `toIntOrNull()`），值域与对应 `toXxx()`
  完全相同，只把 Abort 换成返回 `null`。失败时的 abort 消息见
  [Abort 输出合同](09-nullability-errors.md#abort-输出合同)。

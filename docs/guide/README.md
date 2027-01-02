# Koven v0.111 语言规范

> **性质**：规范性语言规范入口 · **状态**：current（v0.111） · **读取时机**：判断语言语义或实现授权时 · **唯一真源**：本索引导航的 15 个领域页面

<!-- current-guide: v0.111 -->

本规范定义 Koven v0.111。它不是教程，也不描述某项功能何时完成；当前实现事实见
[Architecture](../architecture/README.md)，未来设计见 [Proposals](../proposals/README.md)。
已分离的内部表示、算法与资源合同见 [Compiler Contracts](../compiler-specs/README.md)；
本 Guide 继续作为 Language Reference，语言语义、诊断与强制 Phase 权威不变。

实现查询请从[当前教程](../tutorials/README.md)、[Guide覆盖账本](../architecture/guide-conformance.md)
与[Spec索引](../specs/README.md)进入；它们不改变本Guide的规范承诺。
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

- 当前规范版本为 **v0.111**，完整继承 v0.110，补录并启用两项系统能力：在 `koven.system` 增加[子进程](13-program-runtime-standard-library.md#子进程-process) `Process.status`／`output`／`statusWith`／`outputWith` 与 `ExitStatus`、`ProcessOutput`；在 `koven.io` 增加[终端尺寸与原始模式](13-program-runtime-standard-library.md#标准流信息与环境变量) `TerminalSize`、三条标准流的 `terminalSize()` 与 `stdin.withRawMode`（SPEC-1601）。不新增语法、关键字、诊断码与 IoErrorKind case。见 [v0.111 启用账本](../archive/migrations/v0.111-enablement.md)与[本版启用边界](15-conformance-and-staging.md#v0111-启用边界)。
- v0.110 完整继承 v0.109。在 `koven.io` 增加按路径的[删除、改名与排他创建](13-program-runtime-standard-library.md#文件元数据与目录创建) `File.remove`、`File.rename`、`File.create`，同一打开句柄的定位读 `FileSource.readAt` 与 `FileSink.sync`，符号链接读写、文件身份 `FileId`、只读切片读取 `FileMapping` 与 `Path` 的四个词法查询，以及八个错误原因（`NotSeekable`、`AlreadyExists`、`IsDirectory` 等），不新增语法、关键字、诊断码与 IoErrorKind case。见 [v0.110 启用账本](../archive/migrations/v0.110-enablement.md)与[v0.110 启用边界](15-conformance-and-staging.md#v0110-启用边界)。
- v0.109 完整继承 v0.108，合并启用两项标准库能力：在 `koven.io` 增加[错误原因](13-program-runtime-standard-library.md#同步-io-与资源责任) `IoErrorReason` 与 `IoError` 的第五个字段 `reason`（构造器由 4 参改为 5 参）以及[非阻塞标准输入的等待读取](13-program-runtime-standard-library.md#文件读取流-filesource-与标准输入原始字节) `stdin.awaitBytes`（SPEC-1597）；在 `koven.system` 增加[进程调用名与工作目录](13-program-runtime-standard-library.md#进程调用名与工作目录) `invocationName` 与 `currentDirectory`，`main(args)` 合同不变（SPEC-1600）。两项均不新增语法、关键字、诊断码与 IoErrorKind case。见 [v0.109 启用账本](../archive/migrations/v0.109-enablement.md)与[v0.109 启用边界](15-conformance-and-staging.md#v0109-启用边界)。
- v0.108 完整继承 v0.107。在 `koven.io` 增加[文件元数据与目录创建](13-program-runtime-standard-library.md#文件元数据与目录创建)：`File.metadata`、`File.linkMetadata`、`File.isSameFile`、读写流的 `metadata()`、`FileMetadata` 与 `Directory.create`／`createAll`，不新增语法、关键字与诊断码。见 [v0.108 启用账本](../archive/migrations/v0.108-enablement.md)与[v0.108 启用边界](15-conformance-and-staging.md#v0108-启用边界)。
- v0.107 完整继承 v0.106。在 `koven.io` 增加[文件读取流](13-program-runtime-standard-library.md#文件读取流-filesource-与标准输入原始字节) `File.source` 与 `FileSource`、`stdin.readBytes` 与[标准流信息](13-program-runtime-standard-library.md#标准流信息与环境变量)，在 `koven.system` 增加只读 `getenv`，不新增语法、关键字与诊断码。见 [v0.107 启用账本](../archive/migrations/v0.107-enablement.md)与[v0.107 启用边界](15-conformance-and-staging.md#v0107-启用边界)。
- v0.106 完整继承 v0.105。在 `koven.io` 增加[文件输出流](13-program-runtime-standard-library.md#文件输出流-filesink) `File.sink` 与 `FileSink`，不新增语法、关键字与诊断码。见 [v0.106 启用账本](../archive/migrations/v0.106-enablement.md)与[v0.106 启用边界](15-conformance-and-staging.md#v0106-启用边界)。
- v0.105 完整继承 v0.104。新增 `koven.math` 的[任意精度数值](13-program-runtime-standard-library.md#任意精度数值-bigint-与-bigdecimal) `BigInt`、`BigDecimal`、`RoundingMode` 与 `MathError`，不新增语法、关键字与诊断码。见 [v0.105 启用账本](../archive/migrations/v0.105-enablement.md)与[v0.105 启用边界](15-conformance-and-staging.md#v0105-启用边界)。
- v0.104 完整继承 v0.103。承载 `View` Copyable 元素下标与 `List` 一致、`println` 一次写出与并发 abort 完整输出、同包不同文件同名 `private` 声明以及泛型 enum `when` 值条件从 subject 取类型实参。见 [v0.104 启用账本](../archive/migrations/v0.104-enablement.md)与[v0.104 启用边界](15-conformance-and-staging.md#v0104-启用边界)。
- v0.103 完整继承 v0.102。新增[定位写与同步](13-program-runtime-standard-library.md#定位写与同步)。见 [v0.103 启用账本](../archive/migrations/v0.103-enablement.md)与[v0.103 启用边界](15-conformance-and-staging.md#v0103-启用边界)。
- v0.102 完整继承 v0.101。新增 [标准流字节写入](13-program-runtime-standard-library.md#无库缓冲的-stdout)和 [`Char.isWhitespace()`](13-program-runtime-standard-library.md#文本字节与严格解析)。见 [v0.102 启用账本](../archive/migrations/v0.102-enablement.md)与[v0.102 启用边界](15-conformance-and-staging.md#v0102-启用边界)。
- v0.101 完整继承 v0.100，在块与 lambda 体内新增可换绑的只读借用局部 `borrow var`（[只读游标](10-ownership-borrowing-drop.md#只读游标)），用于不复制、不取得所有权地遍历链表与树。游标绑定单一根，存活期间整个根保持共享冻结。另补充 `when` 分支的顺序容器 `in`、`for` 与解构绑定的收窄、`Unit` 值与 `firstOrNull` / `lastOrNull`。不新增关键字与诊断码。见[v0.101 启用账本](../archive/migrations/v0.101-enablement.md)与[v0.101 启用边界](15-conformance-and-staging.md#v0101-启用边界)。
- v0.71 之前（v0.34–v0.71）的逐版增量记录、历史快照与启用账本均已冻结归档，请从[历史规范索引](../archive/guides/README.md)与 [Archive](../archive/README.md) 追溯；规范启用不等于全部实现或验收完成。
- 未获批准的条件借用结果、v2 动态分发 / `Shareable`、v3 协程及其他候选设计仍不得作为实现依据。

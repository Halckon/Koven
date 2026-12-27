# Guide 示例验证与审计更正

> **性质**：当前实现事实与审计更正账本 · **状态**：current · **读取时机**：核对规范示例、PR #6 审计与实际前端覆盖时 · **唯一真源**：当前 Guide、代码与直接提取示例的测试

## 快照不能混用

- PR #6 合入的 main `3be83b5` 使用 Guide v0.38。审计原文是历史意见，不是实施结果；
  其中“未动”“不存在”等结论不能不经核查就套用到合并后的代码或当前 Guide。
- 整合基线 `9b83ab2` 使用 Guide v0.40，继承 main 文档及已批准切片；真实 v0.39 历史
  已在较早的 `ed0727f` 冻结。后到的 PR #6 不回写该快照。
- 本页记录 SPEC-0238 的更正及 SPEC-0240/0241 的当前前端/native 边界，不修改 PR #6 审计原文、既有历史
  Guide 或冻结验收结果。PR 发布、CI 与 main 合并状态分别核对，不能由本地门禁推断。

## 审计结论更正

| 主题 | 当前可核验事实 | 权威或证据 |
|---|---|---|
| `deinit`、双轨析构“不存在” | main `3be83b5` 的 Guide08/10 已有合同；当前 v0.41 进一步明确 receiver 和清理顺序。合同已存在不等于资源 lifetime/drop/native 已完成 | [成员规则](../guide/08-class-family-members.md#deinit-成员语法与资源析构契约)、[所有权](ownership.md) |
| 所有权原语“未动” | Guide10/13 的 replace/swap 已有可信 typed facts；owned mutable root 的 ownership/SSA/native 由 SPEC-0244 定向证明，field/index/Inout 参数与 closure 来源运输仍未交付 | [原语边界](root-ownership-primitives.md) |
| `RawPtr` 字段必然自动 Copyable | 当前标准环境不绑定 `RawPtr`，测试在名称阶段得到 L0080；不能从 unresolved 类型推导 Copyable，更不能把假定的 double-free 当作已复现事实 | `guide_litmus::raw_pointer_name_is_unresolved_not_proven_copyable`；[类型事实](names-and-types.md) |
| const 位运算 | Guide05 的六个具名中缀操作已由共享值内核完成；单文件/unit const 正向测试覆盖八种整数。Litmus12 保持原始 const 源码，并纳入两条 native 门禁 | [const 合同](../guide/05-declarations-callables.md#封闭-const-expression-与求值失败)；`guide_litmus` |
| `Box<enum>` 与投影/拆箱 | 递归布局/构造/运输的已有证据与 `.value`/`unbox` 的 staged 合同是不同范围；前者不证明后者可执行 | [构造规则](../guide/11-copyability-layout-construction.md#内建-box-身份与实参边界)、[SSA 实现](ssa-codegen-runtime.md) |
| 文档内语法/命名 | Counter mutator 标明 `inout fun`；replace/swap 使用声明端模式且返回类型为 `T`；enum payload 不写字段 `val`；Result 脱糖用 `success`，与 prelude 一致 | [Guide09](../guide/09-nullability-errors.md)、[Guide10](../guide/10-ownership-borrowing-drop.md)、[Guide11](../guide/11-copyability-layout-construction.md)、[Guide13](../guide/13-program-runtime-standard-library.md)、[Litmus](../guide/15-conformance-and-staging.md#规范性-litmus-程序集) |

## 调用借用的现有边界

嵌套参数求值 `accept(read(local), &local)` 已通过单文件与 unit ownership：read 的 shared
loan 结束于 `read(local)`，outer exclusive loan 结束于 `accept(...)`。新增测试分别断言两个
loan 的 call identity、种类和 end span。

交付 callee 的 Borrow 不因参数求值结束而结束：`worker.update(worker)` 在 inout receiver
与 Borrow 实参重叠时仍为 L0135。[SPEC-0243](../archive/specs/0243-receiver-two-phase-borrows.md)
已将两条前端路径改为 receiver reservation、正常 CallEntry activation；规范允许的
`worker.update(worker.read())` 已转为正向断言，普通 `&` 实参仍立即独占。新的定向 suite
另验证 this、字段/index overlap、控制转移、phase facts 与 borrow temporary 清理。
unit SSA/native 已覆盖 class/value class receiver 与源码顺序；single非泛型value class普通
Borrow方法的有界字段读取见[当前接入](receiver-borrows.md#single-普通-borrow-value-class-方法)。
single Inout与unit非根字段/index native仍不在已完成范围，不引入一般NLL或条件借用。

## 直接提取 Guide 的门禁

`crates/lang-frontend/tests/guide_litmus.rs` 通过 `include_str!` 读取当前 Guide15 的 12 个
Kotlin fenced blocks，核对数量、唯一连续编号及每节恰好一段源码。没有第二份可悄悄漂移的
Litmus fixtures；源文档变化会触发重新编译。Guide10/13 API 签名及 Guide11 enum 例子也直接读取。

每个 Litmus 在标准环境下用 MemoryDocument 与 Rooted 两种编译单元输入，核对 source ID、
输入 key 与 package。MemoryDocument 使用固定展示名以验证 package 取自源码头。
两种输入均经过名称、类型、常量验证和所有权入口。成功路径要求诊断为空、
常量和所有权能力准入通过、ownership deferred 为空。同时遍历实际 AST expression 和
type-ref，逐样例锁定 Deferred、Error 或缺失事实的源码节点和种类。已知缺口在确切失败阶段
停止，核对有序诊断码、UTF-8 字节范围与源码切片。

| Guide15 样例 | MemoryDocument 与 Rooted 的前端结果 | 仍需单独验证 |
|---|---|---|
| 1、2、3、5、6、9、10 | 诊断和所有权检查通过，已查节点没有 Deferred、Error 或缺失类型事实 | 各样例的 SSA/native 执行 |
| 7、8 | 诊断和所有权检查通过。Resource、Node 构造目标是非值节点并保留精确无值类型快照 | 其他构造目标及所有 typed 产物 |
| 11 | 诊断和所有权检查通过。循环体已定型，listOf callee 保留 Deferred(Call) | 原始样例的 native 执行 |
| 4 | 原始 return when 通过诊断和所有权检查。Shape qualifier 保留精确无值类型快照 | compilation-unit enum expression condition 与直接 case 实参的 native 执行 |
| 12 | const 和所有权检查通过。BitMasks 非值 namespace 保留精确无值类型快照，两条 native 入口另验 | 其他 Litmus 或一般 constructor 占位 |

旧单文件 checker 只供显式见证。Litmus 4、5、7、8、11、12 及两条派生源码保留原
typed 快照，包括旧构造/namespace Error、赋值 Deferred 和 listOf callee。Counter 的旧
L0135 与两种 Unit 输入的 L0134 各自锁定所有权阶段及同一字段字节范围。

`bash scripts/check_guide_litmus.sh` 运行文档结构检查、23 项 Guide suite 测试及相关
ownership、位运算、inv 与两阶段借用前端套件。派生源码每次替换都要求恰好命中一次。

本门禁同时执行SPEC-0241的3个单文件native与3个SSA定向回归，以及SPEC-0240的
`guide_litmus_12`两条native入口，并执行 SPEC-0243 的 `receiver_two_phase` 定向 SSA/native。它不枚举其他未选前端套件，也不替代其他语言能力的
native验证。SPEC-0242已修复三个旧call-argument失败；五个multifile type历史失败
已由SPEC-0247闭合，PR37两宿主各107项实际通过。旧失败原值保留在[演进账本](../specs/evolution-status.md#已知独立基线失败)，不再列为当前待修。历史门禁见[SPEC-0238](../archive/specs/0238-guide-litmus-gate.md)，增量范围与验收见
[SPEC-0240](../archive/specs/0240-integer-bitwise-execution.md)、SPEC-0241/0242。

## 用户项目测试

[Guide 13 的测试合同](../guide/13-program-runtime-standard-library.md#用户项目测试)通过公开 CLI 验证。
[日志审计项目](../../crates/lang-cli/tests/fixtures/kovenc-test/project.toml)从项目外启动，
[示例测试](../../crates/lang-cli/tests/test_cli/example.rs)核对发现顺序、声明位置、筛选和实际文件读取。
[进程与报告测试](../../crates/lang-cli/tests/test_cli.rs)在第一例覆盖生产源码后验证下一例仍使用发现时的快照，
并检查用户输出不改变退出判定、两个流分别在 65,536 和 65,537 字节时的截断标记。
[项目根测试](../../crates/lang-cli/tests/project_cli/test_roots.rs)覆盖生产隔离、标准源身份与断言重载。

## Return 控制表达式与 Litmus4 的 native 边界

SPEC-0241 的 native 测试直接提取 Guide15 Litmus4，原 `Shape`/`area` 函数不改写；仅追加
显式 `Shape` 局部变量调用 Circle(2)、Rectangle(4,5)、Point，验证 stdout 为 12、20、0。
括号变体保留为等价 parser/frontend 回归，不再作为未修原例的替代。

单文件 lowering 只把已验证的无 payload Copyable enum case condition 降为 tag 比较；
精确检查 construction/ownership identity 与 enum layout，不构造临时比较值。测试另覆盖
不同 enum 的同名 case 及相反 variant 顺序。通用 enum equality、payload/grouped case
condition 和 MoveOnly root 不在此切片内。unit 原例仍在 `Shape.Point -> 0` 返回
UnsupportedNode；single 的直接 case 调用实参仍保留 MissingFact 精确范围回归。
这些边界不通过忽略测试、增加预算或改写 Guide 消除；实际验收见
[SPEC-0241](../archive/specs/0241-return-control-operands.md)。

## 资源载荷的 native 边界

2026-11-14 在 main `51a3aad3` 上以单文件 `kovenc run` 探测 Guide 10 的资源类型传递（`R` 为声明了
`deinit` 的 `class`，绑定后不再使用，观察 `deinit` 是否晚于其后的输出）：

| 形态 | 结果 |
|---|---|
| `List<R>`、`R?`、`value class W(val r: R)` | 可执行，按词法作用域结束析构；前两者有 native 回归 `resource_scope_drop` |
| `enum class Holder { Full(r: R), Empty }` 的值 | native 构建返回 UnsupportedNode |
| `Box(W(R(..)))`、`Box(Holder.Full(R(..)))` | 同上 |
| `Rc(W(R(..)))`、`Rc(Holder.Full(R(..)))` | 同上 |
| `Box(R(..))` | 类型错误 L0117，符合 Guide 08（`Box` 的实参须为 `value class` 或 `enum class`） |

前端分类不受此限：`resource_deinit_type_facts` 断言 `Box<enum>`、`Rc<R>`、`Array<R>`、`List<R>`、
`R?` 与 enum 载荷都判为资源类型。缺口在 lowering，所以这三类形态的析构时机目前不能端到端
观察；未定位到具体的 lowering 节点，也未探测 unit 入口。

## 标准流与字符空白集合

`koven/text/text.ko` 中的 `Char.isWhitespace()` 和 `String.trim` 系列共用 `textWhitespace`。
前者按 scalar 码值判断，后者在合法 UTF-8 边界读取，保留按字节切片的索引。

两条标准流各由标准源调用隐藏的 `stdOutputWriteBytes` 或 `stdErrorWriteBytes`。SSA 的
`StreamWriteBytes` 携带数组的共享 loan 和目标流标记。`llvm/adapter/instruction/text.rs`
从借用数组提取数据指针和长度，复用文本写入的 `emit_stream_write`，无需构造 String。
`llvm/runtime/stdout_write.rs` 用 `StandardStream` 区分进程标准输出、标准错误和调用方提供的文件描述符。
`stdout_write/native.rs` 以指针和长度处理部分进展与重试。`File.writeBytes` 与 `File.writeText` 由文件运行时负责打开、截断和关闭，
标准流路径直接使用进程句柄。`koven/io/stdout.ko` 与 `stderr.ko` 将标准流状态转换为公开错误。
[标准流字节写入](../guide/13-program-runtime-standard-library.md#无库缓冲的-stdout)与字符空白判定的公开入口验收见
[SPEC-1431](../archive/specs/1431-stream-bytes-char-whitespace.md)。

## 普通文件定位写与文件、目录同步

`koven/io/file.ko` 在调用 `fileWriteAt`、`fileSync` 或 `directorySync` 前检查路径中的 NUL。
定位写先检查负偏移与区间溢出。标准源将宿主状态转换为带有公开操作名和原路径的 `IoError`。
前端在两条标准流字节写入原语之后登记这三个隐藏符号，保留既有符号编号。

typed SSA 通过 `FileCall::WriteAt`、`Sync` 与 `DirectorySync` 区分三种调用。
`ssa/verify_operation/file.rs` 校验共享路径借用与 Int 状态，定位写另校验 Long 偏移和共享字节数组借用。
`llvm/adapter/instruction/file.rs` 复用整写的字节数组解包逻辑，将偏移单独传给定位写入口。
[Guide 13 合同](../guide/13-program-runtime-standard-library.md#定位写与同步)的验证范围见
[SPEC-1432](../archive/specs/1432-positioned-file-write-and-sync.md)。

## 网络 owner 与 koven.net

[Guide 13 的网络 owner 与 `koven.net`](../guide/13-program-runtime-standard-library.md#网络-owner-与-kovennet)
从 v0.79 起分片启用，到 v0.99 覆盖监听、TCP 流、UDP、主机名解析、scoped IPv6 与每个阻塞调用的超时。
每片的 native 证据都是公开 CLI 的单文件与项目两条入口，在 Linux 与 macOS CI 上分别运行：

| 范围 | native 证据 | 验收 |
|---|---|---|
| 监听 owner、值类型与错误分类 | `native_cli net_listener`、`net_values`；`net_listener_leaks`（macOS `leaks`）与 sanitizer 导出 | [SPEC-0927](../archive/specs/0927-net0-socket-owner-adapter.md) |
| TCP 流 | `net_stream*`（含故障注入与 IPv6） | [SPEC-0971](../archive/specs/0971-net1-tcp-stream.md) |
| UDP 未连接与已连接 | `net_udp*`、`net_range` | [SPEC-0992](../archive/specs/0992-net2-udp-datagram.md)、[SPEC-1031](../archive/specs/1031-net3-udp-connect-range-write.md) |
| 主机名解析与 `connectHost` | `net_resolve*`；受控 hosts 实路径 `net_resolve_hosts` | [SPEC-1032](../archive/specs/1032-net3-host-resolution.md) |
| scoped IPv6 | `net_scope*`（link-local 部分只在 CI 的 IPv6 作业运行） | [SPEC-1033](../archive/specs/1033-net3-scoped-ipv6.md) |
| 超时 | `net_timeout*`、`net_resolve_timeout_faults`；macOS 用 pf 丢 SYN 实测 connect 超时 | [SPEC-1034](../archive/specs/1034-net3-timeouts-runtime.md)、[SPEC-1044](../archive/specs/1044-net3-remaining-timeouts.md)、[SPEC-1045](../archive/specs/1045-net3-resolve-timeout.md) |

真实 fd 计数与复用对照由 #896 的 Linux fd 严格验收（52/52）记录在
[SPEC-0943](../archive/specs/0943-conditional-resource-observation.md)。宿主差异（errno 到 `NetErrorKind`
的映射、close 被信号中断）按宿主分开记录，不把一个宿主的结论当作另一个宿主的证据；Guide 写明
不保证两宿主一致的地方（例如 scope 指向不存在的接口）以各宿主的记录为准。

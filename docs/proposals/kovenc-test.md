# 用户项目测试工具 `kovenc test`（M1-S4）

> **性质**：非规范候选设计 · **状态**：设计记录（扩展候选未启用） · **读取时机**：实现或评审用户测试发现、隔离及机器结果时 · **唯一真源**：本页的设计建议，实施验收见 [SPEC-0930](../archive/specs/0930-kovenc-test.md)

2026-12-12 本案的单项目合同已获启用，现行条文见 [Guide 13](../guide/13-program-runtime-standard-library.md#用户项目测试)。以下保留评审时点与备选设计。

## 归属与版本

建议在 **Koven 主仓**实现。用户获得随编译器发行的一条命令及同版本的标准库。发现必须知道哪些源属于测试根，检查必须保持项目内部可见性，执行必须取得已经通过检查的函数声明和原生进程入口。外部 runner 目前只能拿到源文件列表、诊断和按名字选择入口的 CLI，缺少能表达这些条件的稳定接口。另建仓库会引入一套发现逻辑和编译器版本配对要求。[生态 M1](../development/ecosystem/M1.md) 已将生产方列为主仓。

| 组件 | 维护位置 | 版本边界 |
|---|---|---|
| 清单、测试发现、执行及事件 | `lang-cli`，纯子命令路由复用 `lang-cli-kernel` | 随 `kovenc` 发行；沿用 frontend 和 codegen 的检查及入口 |
| 断言 | `lang-std/koven/test` 的普通 Koven 源 | 随同一编译器嵌入，仅在测试模式提供内建发行的断言源 |
| CI、IDE、报告转换器 | 消费公开 CLI 与有版本的 JSON Lines | 有独立消费者和发布周期时可独立维护；IDE 集成归 [M3-S5](../development/ecosystem/M3.md) |

2026-12-12 核对的远端 main 和本次基线均为 `2e2f02196`（#814，Guide v0.75）。附件引用的 `1ad8756c5` 是 #813。`feature/spec-0927` 在 `e8af5ced3` 已使用 Guide v0.76 和 ADR-0048 定义本地源码模块，0928、0929 也已有其他工作。本文采用 [ADR-0047](../adr/accepted/0047-project-test-roots.md) 和 SPEC-0930。启用时须对齐当时的主干和模块工作，不能按原稿预计的顺序分配版本。生态 M1 为交付归属，core roadmap 的增项应按发布治理另作决定。

## 使用方式

```toml
schema = "koven.project"
version = 1

[project]
name = "counter"
language-version = "1"
source-roots = ["src"]
test-roots = ["tests"]
```

`src/counter/count.ko` 中定义 `package counter` 和 `internal fun initialCount(): Int = 0`。测试文件 `tests/counter/count_test.ko` 可直接调用它。

```kotlin
package counter

import koven.test.assertEquals

fun testInitialCount(): Unit {
    assertEquals(0, initialCount())
}
```

```text
kovenc test --project project.toml
kovenc test --project project.toml --filter counter.testInitial --list
kovenc --message-format=json test --project project.toml --test-timeout 15
```

`--message-format` 沿用现有全局参数位置。测试命令要求显式 manifest；可选参数各至多出现一次，未知参数、缺值、空 filter、非正整秒或不能表示的 timeout 是 usage error。filter 是对完整限定名区分大小写的字面子串匹配。首版面向单项目，保留 `@` 供未来注解设计。JUnit 转换、并行、分片、覆盖率、调用点追踪及单文件测试均可独立评估。

## 输入、发现与选择

1. 可选 `[project].test-roots` 缺省或空数组均表示没有测试根。路径使用 [ADR-0022](../adr/accepted/0022-minimal-project-manifest-source-discovery.md) 规则。两组根一起检查逻辑重叠；测试加载时验证物理重叠、目录链、符号链接、跨根重复文件及 UTF-8。生产命令读取生产源；发布守卫还应拒绝将新的 `.ko` 产物写入声明的测试根。已有最终路径受现行 no-clobber 保护。
2. 一次测试命令固定一份测试输入快照。验证完整 unit 后，按装入时标记的测试 SourceId 枚举有 body 的顶层普通函数。限定名取实际 package 加函数名，默认包只用函数名。命名约定是 `test[A-Z_]` 开头，如 `testA` 或 `test_empty`；`test` 和 `testament` 都是普通名字。文件名不参与判定。
3. 候选必须是 public（含现行默认可见性）或 internal、非泛型、零参数，返回精确的 Unit 或满足 [Guide 13 进程入口](../guide/13-program-runtime-standard-library.md#process-shape-与选择失败) 的内建 Result<Unit, E>。保留 E 的 Display 身份验证和选中入口所需的类型补全。命名命中但 private、带参、泛型或返回形状错误，报告声明位置并退出 2。测试根内逐个验证候选，合法重载不能掩盖写错的测试。先报全 unit 的语言诊断，再验证全部候选，最后才应用 filter。
4. 每条发现记录保留同一快照中的声明 ID、SourceId、进程形状和声明名的 Span。按限定名 UTF-8 字节序列出，重复合法限定名报歧义。发射使用这条声明身份。现行 [project selector](../../crates/lang-cli/src/unit_build.rs) 在完整 package 内还会接受一个 Array<String> 参数；生产根同名 argv 函数不得挤掉已发现的零参测试。通过现行类型、所有权与最终准入后才可输出列表。`--list` 不生成 object、不链接、不启动子进程。
5. 首版基线只承诺单项目。若模块工作先合入，含依赖图或 workspace 的测试输入在接通前明确报 operational error。后续按被测成员装入它自己的测试源；依赖仅提供生产源，跨模块 internal 可见性由 frontend 执行。LSP 的生产 source-set 仍应可用；测试根的项目诊断归后续 IDE 切片。

## 原生执行与断言

只读取一次项目，逐例生成临时 object、链接独立可执行文件并串行运行。首版允许逐例重复必需的前端检查，各项使用同一份源文本、描述符和标准环境。若重新创建分析产物，先在该产物中核验精确源与声明身份，避免跨分析复用裸 ID。可复用 [project 装配](../../crates/lang-cli/src/project_build.rs)、[入口 Display 补全](../../crates/lang-cli/src/unit_build/process_display.rs)及现有 linker。需要实际修改装配与入口适配；不生成代理 main。特定跨文件资源路径现有限定为两个用户输入，增加第三份测试文件可能失去原有准入；T2 必须实测并记录支持边界，禁止把两个 SourceId 的证明推到任意多文件。

子进程 cwd 为 manifest 目录，继承环境，stdin 为空，不传程序参数。每例默认 60 秒，计时从成功启动开始至进程结束和两条输出管道收完。父进程先退出而后代仍持有管道时，deadline 继续有效。扩展 [RunControl](../../crates/lang-cli/src/run_control.rs) 的进程组监督，使用单调时钟；超时终止本例进程组并回收，后续测试继续。收到 SIGINT 或 SIGTERM 时沿用 run 的信号合同，停止后续编译和启动，清理临时目录。宿主进程监督、编译、链接或启动失败终止该次命令。

两条管道并发持续排空，每条仅保留前 65,536 字节并独立记录截断标志；截断后的字节也须读取。超过上限后才做截取会造成无界内存，提前关闭管道会改变子进程结果。每个终态及时输出并释放缓存；人类模式失败时随条目显示详情，结束时只汇总数字。stderr 可以含换行、NUL、用户自写前缀或不完整的 runtime 报告。状态来自原始 ExitStatus 和监督事件，文本仅用于解释。

| 观察 | outcome | 展示依据 |
|---|---|---|
| 正常退出 0 | passed | Unit 或 Ok(Unit) |
| 已验证的 Result 入口正常退出 1 | returned-error | 现行进程桥的 Err 退出合同；报告写入失败也属此类 |
| SIGABRT | aborted | 保留信号和 stderr，含断言与其他 abort |
| 其他非零退出或信号 | crashed | 保留真实退出码或信号 |
| 到期由监督器终止 | timeout | 单独记录时限；外部中断则终止整套测试 |

候选断言从 `fail(message: String): Nothing`、`assertTrue(condition: Boolean, message: String): Unit`、`assertFalse(condition: Boolean, message: String): Unit`、`assertEquals(expected: Int, actual: Int): Unit` 起步；扩展到 Long、Boolean、Char、String 各须原生正反例。失败使用 `error("assertion failed: ${message}")`。Koven 只有 `${…}` 才插值。T4 的第二批保留原稿的两种泛型候选：`fun <T : Equatable> assertEqualValues(expected: T, actual: T, message: String): Unit` 和 `fun <T : Display> assertDisplayEquals(expected: String, actual: T): Unit`。使用不同名字避免与具体重载同时适用。仅在完整发行组合的借用及原生正反例通过后纳入。标准源按宿主分配的身份登记，测试源与标准源即使有相同的逻辑路径也不能混淆；纯 Koven 断言不需要授予 intrinsic 权限。普通编译复用普通标准源集合；例如仅靠内置断言包的 import 在普通项目中应得到未解析诊断。

## 报告合同

stdout 在机器模式只含逐行 JSON 对象，每行均有 `schema="koven.test-event"` 和 `version=1`。frontend 诊断走 stderr 现有 JSON Lines，usage/operational 错误沿用现有 CLI 的 stderr 文本。捕获的用户输出只作为对象数据，以 UTF-8 解码且非法序列用 U+FFFD 展示，随后 JSON 转义。声明定位使用根身份拼逻辑路径，行列从 1 起，列按 Unicode scalar。abort 的原始位置仍可指向断言库内部。

```json
{"schema":"koven.test-event","version":1,"event":"listed","name":"counter.testInitialCount","location":{"path":"tests/counter/count_test.ko","line":5,"column":5}}
{"schema":"koven.test-event","version":1,"event":"summary","mode":"list","status":"listed","selected":1,"filtered_out":0,"passed":0,"failed":0,"not_run":1}
```

执行时每个结束的测试产生一个 `test` 事件，含同一 name/location、outcome、duration_ms（非负整数）、exit_code/signal（正常退出给整数退出码，信号退出给原始信号整数，其余填 null）、timeout_seconds（仅 timeout 填本例正整秒上限，其余填 null）、stdout/stderr 和两个流各自的布尔截断标志。候选示例：

```json
{"schema":"koven.test-event","version":1,"event":"test","name":"counter.testInitialCount","location":{"path":"tests/counter/count_test.ko","line":5,"column":5},"outcome":"passed","duration_ms":3,"exit_code":0,"signal":null,"timeout_seconds":null,"stdout":"","stderr":"","stdout_truncated":false,"stderr_truncated":false}
{"schema":"koven.test-event","version":1,"event":"summary","mode":"run","status":"passed","selected":1,"filtered_out":0,"passed":1,"failed":0,"not_run":0}
```

例如限时 2 秒的子进程由监督器以 SIGKILL 结束，其事件可以是：

```json
{"schema":"koven.test-event","version":1,"event":"test","name":"counter.testSlow","location":{"path":"tests/counter/slow.ko","line":3,"column":5},"outcome":"timeout","duration_ms":2011,"exit_code":null,"signal":9,"timeout_seconds":2,"stdout":"","stderr":"","stdout_truncated":false,"stderr_truncated":false}
```

超时也可能发生在直接子进程正常退出、后代仍持有管道期间；保留已经观察到的直接子进程退出码，outcome 仍为 timeout。

发现成功后只发一个终结 summary；`selected = passed + failed + not_run`。执行零选中（包括被 filter 全部滤掉）为 `status=no-tests`、退出 1；列举零选中为 `listed`、退出 0。全部执行且通过为 0，任一测试失败为 `failed`、退出 1。选集确定后，本例若在编译、发射、链接、启动或监督时出错，保留已发出的事件，当前和后续未得到终态的测试计入 not_run，summary 为 `error`、退出 2。发射阶段返回可渲染的语言诊断时仍以所选格式写 stderr，并遵守这项退出规则；用户中断为 `interrupted`、退出 128 + 信号编号，受中断测试计入 not_run。选集确定前的语言诊断退出 1，usage、项目或候选形状错误退出 2，中断退出 128 + 信号编号；以上三种情况 stdout 均为空。机器消费者应同时检查退出状态、终结事件及计数；报告写入失败或宿主被强杀可能导致事件流不完整。确定性保证针对发现顺序、逻辑位置及受控 fixture；耗时与用户程序自己的输出可变。

## 分期与验收

| 阶段 | 可独立验收的工作 | 必须能抓住的回归 |
|---|---|---|
| T0 设计和基线 | 修订 proposal、proposed ADR、draft Spec；用当前 CLI 实测普通项目入口。按主干状态定 Guide 版本并取得启用决定 | 核对同名 argv、跨文件 internal、Err 与 SIGABRT；清楚标出实验和新命令的区别 |
| T1 清单与装配 | 扩展严格 manifest 和 loader，按命令选择源，保留 SourceId 来源 | 老项目、空根、未知字段、跨根嵌套/别名、重复物理文件、无权限、不加载测试体、输出路径保护 |
| T2 发现与列表 | 进入现有 kernel 路由，复用 validated unit 和精确 entry，补 help、Kani 与 Lean | 同包跨根重载、非法签名、筛选前诊断、Unicode 位置、零列表、第三份源加入资源 fixture；验证 list 不调用链接器 |
| T3 运行与协议 | 串行启动、取消和 deadline、双流限长、逐例事件与最终汇总 | 一个 abort 后仍运行；Err、普通信号、零选中、超额双流、后代持管道、fixture cwd、中途链接/启动失败及中断后无残留 |
| T4 断言标准源 | 测试模式装入已验收的断言；与生产命令隔离 | 各签名的原生成功/失败、动态消息、用户同路径无额外权限、普通构建无法依赖发行的断言 |
| T5 组合验收 | 同一个最小用户项目跑 list/filter/run，人类与机器输出对照；回填 Spec 和 Architecture | 在现有 macOS 15 与 Ubuntu 26.04 CI 矩阵跑相同 fixture，核对两宿主退出码和逻辑位置；记录测试数与耗时后再决定是否共享编译产物 |

复用双宿主 [CI](../../.github/workflows/ci.yml) 的 `check_integration.sh → check_core.sh → cargo test --locked -p lang-cli --no-fail-fast`；交付时验证本片实际命中。路由证明放入既有 [F6 workflow](../../.github/workflows/parser-formal-f6.yml)，扩展已执行的 Kani harness；Lean 用 `python3 scripts/verify_f6_lean.py --filter f6_cli_subcommand_dispatch` 同时校验构建与公理。运行阶段只在本地或 CI 有实际结果时登记通过。

## 基线实验

本节使用 v0.75 已有的普通 project 入口检验设计前提。新命令的验收在 [实施合同](../archive/specs/0930-kovenc-test.md) 单独记录。

构建命令为 `cargo build --locked --offline -p lang-cli`。输入为 main `2e2f02196`、macOS 26.6.2 arm64、LLVM 21.1.8，debug 二进制 SHA-256 为 `a301ef638cfbd0e46a62d088d95a58f9a2dd227c18e7212f1a9d06ddb438087a`。实验把测试目录显式填入 v0.75 的 source-roots，用 `kovenc run --project project.toml --entry <限定名>`，另用 build 后直接执行观察真实信号。

| 实际输入 | 观察结果 | 对设计的影响 |
|---|---|---|
| 同一单元的不同源文件调用 internal，另一个包显式 import | 两个入口均退出 0，输出 `value=7` | 单项目可沿用原有可见性 |
| 测试根中的零参函数和生产根中的同包同名 argv 函数 | 普通 run 退出 1 并报 `ambiguous (2 valid candidates)` | 保存精确声明身份；test 单独映射 operational 为 2，直接封装 run 会混淆失败类型 |
| Unit、Ok(Unit)、多行 Err、动态 error | 前两者为 0；Err 为 1 且 stderr 保留第二行；run 遇 abort 为 134，直接启动产物观察到 SIGABRT | 宿主观察原生状态，报告正文作为输出数据 |
| 普通包提供 Int 等值断言 | 成功为 0；失败为 SIGABRT，消息含两个数值且位置指向断言库；`$message` 按字面输出 | 采用 `${message}`，另报测试声明位置 |
| 五个具体等值重载连同泛型断言 | 完整项目 check 为 0，但 native 报 `InvalidModel`。单独测试的 Int、String 可以执行；原草案的 Boolean 写法也单独重现 native 失败 | 以组合原生用例确定可发行的 API，每个重载加入后复跑整包 |
| 四个最小 API 同装；另试完整库的 Boolean 修正 | 最小库全部正例返回 0，两种布尔条件断言失败都能输出动态消息。Boolean 等值失配改按 expected 分支给出两种固定文本后，五种重载与两个泛型断言在同一项目里共同通过原生正例，两个 Boolean 反例均按预期 abort | 可从最小库开始验收，再接入这份已试过的组合；无需为修正消息新增 intrinsic |
| 单独测试泛型等值和 Display | Int 的 Equatable 样例通过；带 deinit 的 Guard 经 Display 断言后仍可读取，且观察到一次析构 | 这两个实例给后续扩展提供正例，仍需与整个断言包组合验收 |
| [现有双源资源用例](../../crates/lang-cli/tests/project_cli/conditional_resource.rs) 增加一个仅打印的测试源 | 双源 check/run 为 0；三源 check 为 2、build 为 1，均报告 `ownership analysis contains deferred codegen facts` | 公开首版范围需保留此已知限制；若要求此类项目也可测试，须单独交付携带正确来源证明的资源准入，再用未授权反例复验 |

这些实验尚未覆盖用户测试命令、Linux 或 CI。正式度量以同一宿主、固定输入分别记录发现、编译、链接和运行耗时。

## 单项目之后的演进设计（2026-12-13）

基线 main 4b5f32d23 的项目读取器未提供成员图。工作区发现、模块可见性、测试选择是三个不同问题。
保留主仓实现，按 [SPEC-0956](../archive/specs/0956-project-test-compatibility.md) 先交付能独立验收的单项目增量。

### A 的成员扩展前置

待项目图进入主干、以新 ADR 取代 ADR-0047 的单项目边界并明确启用新版 Guide 后，先支持显式成员清单，
再支持工作区批量选择。沿用届时 project 的成员定位方式，不另解析清单，不按目录推断依赖。
对 app → common 和无关成员 other 的验收矩阵如下。

| 选择 | 编译输入和可见性 | 发现和执行 |
|---|---|---|
| app 成员 | app 生产和测试同模块，允许 internal，private 限文件。按项目图加载依赖生产闭包，只允许项目合同可见的声明 | 仅 app 测试，cwd 为 app 清单目录 |
| common 成员 | 不装入 app、other 的源码或测试 | 仅 common 测试 |
| 整个工作区 | 先验证完整图，再为每个成员独立准备测试单元。不得扁平拼接、共享测试符号或把成员关系变成依赖 | 以规范化成员相对路径、原有用例键稳定排序，逐成员执行 |

负例覆盖重复成员、越界、环、未声明依赖、跨成员 internal、依赖测试泄漏。两成员同名用例必须能分别筛选，
成员目录下的同名数据文件须读到各自内容。单项目保持 v1 事件；批量事件候选 v2 显式附成员键，
全局汇总一次。预检出错退出 2 且不启动用例；过滤后整体为空退出 3，部分成员为空不掩盖失败，失败退出 1。
成员图身份参与任何缓存键。上述选择和协议均待项目合同确定，当前继续拒绝 workspace 和 dependencies。

### A → D → B → C 的后续决策

先证明增加测试文件不改变生产资源事实的来源，再用实际日志程序暴露生产与测试入口差异。
以固定规模测量发现、单例、全量的端到端成本；只有分析确证的热点才考虑复用前端产物，
随后评估单次链接和子进程分派，保留逐例进程隔离，最后才评估并发。
已启用的四个断言只借用检查 Nullable 和 Result 的状态，成功后仍能使用原值，且不要求载荷可复制或可显示。
集合比较需另定元素约束、顺序及失败摘要。调用点定位需单独验证来源映射，不能由 stderr 文本猜测。

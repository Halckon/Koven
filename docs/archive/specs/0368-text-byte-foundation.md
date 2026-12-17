# SPEC-0368: 可信文本扩展与 UTF-8 字节往返

> **性质**：实现合同 · **状态**：done · **读取时机**：实现或验收文本字节基础时 · **唯一真源**：本 Spec 的交付边界；语言语义以 Guide 为准

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | `KOV-P4-0368` |
| 所属 Phase | Phase 2、3、4、5 |
| 主里程碑 | CORE-V1-M1 / ECO-V1-M1，M1-S1 基础实现 |
| 语言规范 | [Guide v0.47 文本合同](../../guide/13-program-runtime-standard-library.md#文本字节与严格解析)、[受限标准扩展](../../guide/05-declarations-callables.md) |
| 前置 Spec | [0367 String 长度不变量](0367-string-length-invariant.md)、[0349 Result](0349-builtin-result-and-check.md) |
| 批准依据 | [生态持续实施授权](../../development/ecosystem/governance.md#立项与依赖)，现行 Guide 已启用本片表面 |
| 关联 ADR | [0018 String ABI](../../adr/accepted/0018-string-owner-runtime-abi.md) |
| 语言语义变更 | 否 |
| 阻塞项 | 无语义阻塞；实现与动态验收未完成 |

## 1. Goal 与输入身份

从 main `da5d93013125974fa8d736a541aee3ab727407c7` 建立
`feature/spec-0368-text-byte-foundation`。让单文件与 project 公开 CLI 通过显式导入使用
UTF-8 字节长度、独立字节副本、严格解码、按字节切片与可恢复连接，保持调用期借用和独立返回 owner。
不能以 helper、SSA 单测或仅一种入口代替真实公共调用的 build/run 验收。

## 2. 范围与实现边界

- 标准源码资产固定为 `crates/lang-std/koven/text/text.ko`，包为 `koven.text`；宿主按实际
  SourceId 授权，不从包名、文件名、路径或源码文本推断可信身份。
- 实现 `String.byteLength`、`String.toBytes`、`decodeUtf8`、`String.sliceBytes`、
  `String.checkedPlus` 及 Guide 定义的 TextError。签名、错误优先级和偏移口径以 Guide 为准。
- 扩展选择复用 package/import 可见性和 canonical callable 身份；String 扩展只接受可信
  标准源、Borrow receiver 和普通 owned 结果，不能借用 N1a 的 carrier/from 合同冒充。
- 标准源承载公共函数及可表达的范围检查、错误构造和长度策略；受控 runtime 只补存储读取、
  UTF-8 检验和复制所需边界。先核对并复用既有容器生成、String 连接／分配和 argv UTF-8 扫描。
- typed 产物明确发布调用及 receiver 事实；ownership、SSA/verifier、LLVM 消费这些事实，
  不从函数拼写或 AST 重新猜测语义。两前端入口与两 CLI 模式不得出现准入／清理分歧。
- 返回 String／Array 均独立持有数据；输入保持有效。保持 Int 长度不变量、OOM Abort、
  空值／空缓冲行为、UTF-8 与内嵌 NUL，不以 lossy decoding 或截断换取成功。

## 3. 非目标与后继

本片不交付 split／lines 的业务扫描、parseLong／格式化、IO、任意用户扩展或公共 FFI。
TextError 按现行合同保持完整分类；EmptySeparator 的实际产生路径随 split 后继交付，不能
用占位 split 函数伪装能力。本片归档后 M1-S1 仍须落实 split／lines，M1-S2 与 M1-S3 仍开放。
不改变 clone intrinsic、现有 Range Borrow 返回合同、用户同名声明语义或未启用语言能力。

## 4. 验收矩阵

| 主题 | 必须证明的结果 |
|---|---|
| 来源与导入 | 显式导入成功；未导入、伪造同包／同路径／同名源码不能取得标准能力；普通同名 callable 不被劫持 |
| 扩展签名 | 非标准源、错误 receiver／模式／结果、carrier/from 签名被拒绝；N1a 与 clone 回归不变 |
| 字节长度与复制 | 空串、ASCII、中文、多字节 scalar、NUL 长度与全部字节准确；副本不别名输入，销毁顺序独立 |
| 严格解码 | 合法边界及完整往返；孤立 continuation、非法 lead、overlong、surrogate、超 Unicode 范围、截断拒绝 |
| 错误偏移 | 有效前缀后的非法 continuation／截断报告序列起始字节；首错稳定，不按 Unicode 字符计数 |
| 字节切片 | 负数、反向、越界为 InvalidRange；有效范围的非 scalar 边界为 NotScalarBoundary；边界空切片有效 |
| 可恢复连接 | 两输入各求值一次、保持 owner；正常结果独立；超限仅返回 null；OOM 仍 Abort，不先复制超额输入 |
| 所有权与控制流 | 借用命名值／字段／临时值、结果早退、错误分支与容器持有结果均正确清理；输入后续可用 |
| 公共入口 | 单文件/project 的真实 import、check、build/run 与输出／退出码一致，不能只测手工注入标准源 |
| 回归与平台 | 双宿主官方 CI、既有 String／argv／Range／Result 行为、尺寸与文档门禁、独立审查 |

长度上限用合成长度和受控分配器探针覆盖，不真实分配 GB 缓冲；明确区分守卫证据与正常
小输入的真实编译运行。运行失败、被忽略或未运行项单独记录，不作通过计数。

## 5. 实施顺序

1. [x] 盘点可信来源、扩展选择、ownership 与 native 接入点及直接调用者，确认既有能力和缺口。
2. [ ] 建立失败用例；接通标准源／TextError 和精确 String 扩展事实，验证防冒充及原有扩展回归。
3. [x] 补充最小字节读取、严格 UTF-8 与复制边界；用 Koven 标准源组合公共接口，验证字节往返与错误偏移。
4. [x] 验证切片和 checkedPlus 的边界、求值次数、OOM 与 owner 生命周期，补齐两种公开 CLI 入口。
5. [ ] 独立审查共享逻辑与最大剩余风险，修复并复核；同步实现事实、官方 CI 与验收账本。
6. [ ] 验收通过后归档、同步库存和里程碑；最终 head 全部适用检查结束后合并 PR。

## 6. 当前证据

已编写来源授权、byteLength／toBytes／checkedPlus 的两套前端签名绑定与 canonical
扩展候选选择，以及来源防冒充、签名拒绝、owned 结果、导入／alias／遮蔽用例。
unit 已为 sliceBytes 使用内建 Result 的 canonical 声明及授权文本源的 TextError enum 身份，
并补充未授权 Result／外部同名 TextError 的拒绝用例；旧单文件 checker 尚无同等 Result 身份接线。
此部分尚未编译或执行测试；标准源加载、公共函数、完整的双入口结果身份、
ownership 至 native 链路均未完成，不能据此宣称公开 API 可用。
独立静态审查覆盖授权身份、签名限制、候选选择、this 与构造点，未发现确认缺陷；
提出的跨文件覆盖缺口已补测试源码，仍待动态验证；复核发现顶层 inout 扩展先被 Parser 拒绝，
已从要求解析成功的类型测试数组移除该错误夹具。文档结构检查（821 篇）与 diff 检查通过。
前置 SPEC-0367 已由 PR #233 合入上述 main；其证据不能替代本片接口、来源或运行验收。
后续逐项记录精确输入提交、命令、实际结果和稳定 CI 来源，原始日志保留在仓库外。

首片提交 `2a749117cf4e5cf429f51d032baef6bb930eeacf` 的
[PR #235 CI](https://github.com/Halckon/Koven/actions/runs/40926038826) 在文档／CI 规则测试失败：
新增 `type_text_extension` 后精确选择数量应从126变为127，旧清单断言未同步。
464项规则测试中该项失败；Rust 编译与运行作业被跳过，不能视作前端通过。
已同步精确数量并增加新目标只出现一次的断言，等待修复提交的官方验证。

`1c753cdf97ad721f777b18e8d6c9e2f9c186dba8` 的
[Linux Check／Clippy](https://github.com/Halckon/Koven/actions/runs/40926568205/job/123634034551)
在 Clippy 将11项缺失公开 API 文档告警提升为错误后失败；已补齐对应枚举与查询方法的说明，
未放宽 lint。行为测试仍未执行，macOS 尚未形成验收证据。

unit SSA 现已接入文本 receiver 首个共享借用参数，DirectCall 按相同顺序前置该实参，
保留原调用求值与清理帧；String 运算从扩展 this 的真实引用读取 entry Borrow binding。
独立审查发现并闭合 this 原先误入 nominal receiver 路径的问题，继续核查 instance planner
未发现 owner=None 的额外阻断。`text_extension_tests` 新增 SSA／LLVM／native ABI 夹具，
断言非 carrier 的 owned 结果、两次分配的逆序释放及输入后续可用；尚未执行。
夹具的常量 byteLength 仅隔离验证 receiver ABI，不作为真实字节长度算法或公共 API 证据。

已将 argv 的严格 UTF-8 扫描提取为共享 `llvm/utf8.rs`，以 target-usize MAX 表示成功，
否则返回首个非法序列的起始字节；argv 仍比较成功标记后走原 operational failure 路径。
新增 native 夹具以 Rust `valid_up_to()` 为独立 oracle，覆盖30组序列／边界及全部256个
单字节输入。独立静态审查核对 PHI、受长度支配的读取、续字节范围及错误起点，未发现确认缺陷；
LLVM verifier 与 native 测试尚未执行，decodeUtf8 公共函数仍待接线。

两套 checker 已建立五个存储原语的固定类型合同与 host SourceId 门禁，复用普通实参映射和
调用完成检查，仅为本次新增的成功调用发布 `TextPrimitiveKind`。内部原语不作为公共文本 API。
新增来源、参数类型／数量／模式、具名／泛型误用和普通同名函数测试；独立复核修正两处候选
集合类型错误，并核对错误原子性、嵌套调用定位及 trial 回滚，未发现其他确认缺陷。
原语事实尚未接入 SSA／LLVM，测试未执行，不能据此声称字节读写已可运行。


远端输入 `719957bc1e703afa363bd3b7db6ec423735f5c08` 的双宿主 Check／Clippy 通过。
[Linux 首轮行为测试](https://github.com/Halckon/Koven/actions/runs/40927257708/job/123640764286)
中 frontend lib 229 passed、0 failed、0 ignored；codegen 2478 passed、1 failed、0 ignored。
新增 receiver fixture 在类型阶段失败：把 Int 结果直接传入当前只接受 String 的 println。
已改为先断言数值再输出 String 标记；此失败未进入该用例的 SSA/native 断言，后续 stage
integration 未运行，不能把新增 type_text_extension 目标记为通过。

当前继续增加 StringByteLength／StringByteAt 的 IR-local 操作、严格 Int/UByte/shared-loan
verifier、unit typed-call 消费与 LLVM 字节读取；复用现有参数 loan／cleanup 和 String view。
新增 UTF-8／NUL／owner 保留、空串长度、负索引／末端／空串 Abort 与错误结果／已结束
loan 的用例。独立静态审查未发现确认实现缺陷；指出 ended-loan 测试互相掩盖的风险后，
已改为分别检查两条操作的错误位置。上述新增代码尚未经过 Rust 编译或 native 动态执行；
其余 UTF-8／复制原语的 SSA 接入和公开标准源码仍未完成。

同一输入的 [macOS 测试](https://github.com/Halckon/Koven/actions/runs/40927257708/job/123640764153)
也在该 receiver fixture 的 L0084 类型检查处失败；frontend lib 229 passed、0 failed、
0 ignored，codegen 2477 passed、1 failed、1 ignored。忽略项仍为需要 debugserver 权限的
LLDB 断点用例，不能算通过。当前字节读取片的尺寸门禁通过，未增加尺寸例外。

输入 `a49749498294620eec65229de3bec57cf6955c8d` 的
[Linux 编译门禁](https://github.com/Halckon/Koven/actions/runs/40930435335/job/123647622119)
发现 UTF-8 native fixture 使用了 Inkwell FunctionValue 不提供的 set_name；已核对锁定依赖
0.11.0 的真实 API，改用 as_global_value().set_name，独立提交修复。该 head 尚无新增 native
通过证据。

当前新增 Utf8ErrorOffset 的 Array<UByte> shared-loan SSA 接入，unit 调用复用原有参数
清理；LLVM 复用共享 scanner，将合法标记映射为 Int -1。测试补充截断序列起点、空数组、NUL、
输入数组继续可用，以及 List／Int 元素／signed Byte／exclusive／ended／错误返回类型的精确
instruction 拒绝矩阵。独立静态审查确认构造、header、Int 映射、分配计数和错误定位，无确认
缺陷；这些新增用例仍未编译执行，不代表 decodeUtf8 公共 API 已交付。

输入 `c6cf4166ee8d205b2688d08b9ae146f9b7231505` 的
[官方 CI](https://github.com/Halckon/Koven/actions/runs/40931185019) 双宿主 Check／Clippy
已通过；两个 Targeted Tests 作业仍在运行，尚不记为行为验证通过。

新增 StringCopyBytes／StringCopySlice 的 shared-loan SSA 和 unit 调用接线。数组复制先做严格
UTF-8 检验；区间复制先做 Int 范围与顺序检验，再检查两端 scalar 边界，末端不读越界字节。
两者复用既有 String.clone 的独立分配与空串路径，底层非法输入 Abort；公开 Result 分类仍须
由后续 Koven 标准源码完成。测试覆盖独立 owner／逆序释放、NUL／空复制、非法 UTF-8、
负数／反向／越界与非 scalar 边界；CopyBytes 复用精确 Array<UByte> verifier 拒绝矩阵。
独立审阅发现非法 UTF-8 fixture 的零分配计数会提前 Abort，已修为只允许源数组的一次分配并
复核，错误文案断言保留；Abort 用例不作为释放计数证据。文档、diff、尺寸门禁通过，未扩大
尺寸例外；本复制片尚未经过 Rust 编译和 native 执行。

上述 `c6cf4166` 的双平台 Targeted Tests 均在 frontend 内建身份清单断言失败：
新增五个文本存储原语未同步 expected 名称；两宿主均为 228 passed、1 failed、0 ignored，
codegen/native 与 stage integration 尚未运行。已同步精确清单，并逐个断言 TextPrimitiveKind
绑定，保留唯一性检查，独立提交测试修复；不改变授权或生产语义。

已加入真实 `koven/text/text.ko` 并由共同 CLI loader 在 ranges／Result 后加载授权；公共算法
与错误分类留在 Koven。独立审阅确认直接 This capture 会被现有 closure layout 拒绝，已改由
私有 Borrow 参数 helper 承载同步 Array 生成，复用现有 Symbol shared capture。
新增真实单文件/project check、build、run 测试：UTF-8／NUL 往返、切片／非边界错误、
InvalidRange 优先级、非法 continuation／截断起始偏移、checkedPlus、动态 source 后继续
使用字节副本；另覆盖未导入与非授权原语拒绝。普通成功运行不替代 source 实际释放时序的
SSA 或 sanitizer 证据。标准资产存在测试与 loader 身份／完整类型所有权测试已同步。
公共源码与新测试已经过独立静态复核，尚未编译和运行；Result<String, TextError> 的完整
native 使用与所有验收矩阵仍需实际验证，保持 in-progress。

新增 checkedPlus 受控 native 探针直接读取标准源码中的实际函数体：合成合法输入长度
Int.MAX_VALUE + 0 必须到达分配器，+1 必须不分配并返回 null；小合法长度模拟 malloc
失败必须产生 allocation-failed Abort。不可读 bytes 用于暴露提前访问，不证明 GB 成功复制或
析构。公共 CLI 场景增加 left／right 标记与 xy 输出，要求左右各求值一次及真实小输入结果。
独立静态审阅已核对源选择、ABI、守卫／分配顺序和预期输出，无确认缺陷；新增用例尚未运行。
当前远端 `4fad95e6` 的 Linux Check／Clippy 已通过，macOS Check／Clippy 仍排队，继续跟踪
[同一 CI](https://github.com/Halckon/Koven/actions/runs/40932966990)，不将排队记作通过。

本地真实 CLI 首次执行暴露标准源码 scalarBoundary 将 UByte 与默认 Int 字面量比较的
L0085；仅补注解仍产生 L0084，最终使用明确 UByte 变量和 `128u`／`192u`。公共夹具的
NUL 改为 Guide 定义的 `\0`，Array<UByte> 的返回字面量使用无符号后缀。修正后真实 CLI
前端检查与未导入／非授权原语拒绝测试通过；完整正向 build 仍报 lowering MissingFact。
逐项真实 CLI 隔离已确认 toBytes、sliceBytes 成功与 NotScalarBoundary 错误路径可运行，
失败定位为 checkedPlus 返回的非 null String 读取；只判断其非 null 并输出固定 marker 的
真实 CLI 已成功。实际标准函数体的 overflow／分配边界／OOM 探针 1 passed、0 ignored，
不能将返回值的 smart-cast 读取缺口归因为长度策略。这些结果不构成整个公开 API 的完成验收。

MoveOnly enum 消费补片先以真实泛型 String payload 用例取得失败：0 passed、1 failed、
0 ignored，失败发生于首个 when lowering。现仅为 Name／透明 Group 的既有 owned binding、
且主体链无该 owner 的 AfterExpression 析构事实，开放普通分支传递；每次判别读取当前
重绑定 owner。共享 enum payload place 校验用于借用，保留具体泛型类型／case／field 身份，
不以 MoveOnly Read 复制 payload。独立审阅发现字段借用漏登 shared_field_roots，已修复并复核。
完整 enum 定向组 14 passed、0 failed、0 ignored，包含局部变量、own 参数、Group、连续
when、相反分支顺序、一个分支提前返回与另一分支正常借用，以及真实 3 次分配／3 次释放。
原主体 ASAP-drop 拒绝保留，补充 Group 与 temporary subject 拒绝。所有分支都直接 return
的 statement when 仍在 callable lowering 报 MissingFact；未将该形态纳入通过范围。
代码生成 crate 的 all-targets strict Clippy、diff 与尺寸门禁通过，未扩大尺寸例外。

另以真实 Result／text 标准资产和宿主 SourceId 授权验证 decodeUtf8：1 passed、0 ignored，
精确输出 é／NUL，动态核对两份独立分配按 decoded→bytes 释放（分配顺序
0=array、1=String，释放顺序 1、0）。源码后续仍读取 bytes.size，但此计数不证明 decoded
在 size 求值之前释放。该证据补充 Result payload 借用，不代替双平台完整矩阵。

远端 `4fad95e6` 的上述 CI 后续结束：macOS Check／Clippy 作业为 cancelled（未执行步骤），
Targeted Tests 与 preview 均跳过，CI 汇总失败。Linux Check／Clippy 成功不能替代缺失宿主及
行为验收；本地补片结果也不覆盖该次远端输入。取消原因未在作业结果中说明。

### nullable String 读取补片（2026-10-30）

新增真实源码回归先重现非空 String 读取的 MissingFact（0 passed、1 failed、0 ignored），
随后在 unit per-family 路径复用 NullableBranch／If proof／既有清理协议，不新增 LLVM 表示。
仅接受函数体直接 statement-if、named owned String?、精确 niche 布局及真实非空借用事实；
普通源函数与绑定的 String println 共享 owner／loan 身份校验。再次判断重新取当前 owner，
不沿合流复活旧 proof。修正文本夹具的 UByte 字面量，以及 project build 与单文件 build
复用同一输出路径导致的测试失败，未放宽前端类型或输出覆盖规则。

本地使用 LLVM 21、独立 target 和 `--offline` 串行运行下列检查：

| 命令（省略环境与 target 参数） | 实际结果 |
|---|---|
| `cargo test -p lang-codegen --lib nullable_string` | 5 passed、0 failed、0 ignored |
| `cargo test -p lang-codegen --lib text_` | 16 passed、0 failed、0 ignored |
| `cargo test -p lang-cli --test native_cli text_bytes` | 2 passed、0 failed、0 ignored |
| `cargo test -p lang-codegen --lib unit_lower::control::nullable_if` | 6 passed、0 failed、0 ignored |
| `cargo test -p lang-codegen --lib unit_lower::nullable_proof` | 1 passed、0 failed、0 ignored |
| `cargo test -p lang-codegen --lib utf8_error_offset_native` | 1 passed、0 failed、0 ignored |
| `cargo clippy -p lang-codegen --all-targets -- -D warnings` | 通过 |

公开 CLI 正向测试现已实际通过单文件和 project 的 import／check／build／直接运行及 CLI run，
包括 checkedPlus 返回值读取、左右输入各求值一次、字节往返与错误分类；另一项覆盖导入／
宿主授权拒绝。共享 scanner 的动态矩阵覆盖30组序列和全部256个单字节输入，不代替公共
decodeUtf8 全矩阵。nullable native 回归覆盖重复读取、反向条件、合流后再次判断及空串非 null。
内部 fault tests 核对错误 binding／owner／inner／niche／scope 与 pending operand／frame；
独立审查发现 pending 拒绝可能被已结束基本块掩盖，已改为精确 UnsupportedNode 和状态不变
断言，并复核通过。per-family 的未实现控制转移拒绝不作为所有入口均不支持的结论。

本补片尚未取得最终 head 双宿主 CI；字段／临时借用、容器持有结果、公共完整 scalar／错误
矩阵和所有分支直接 return 等剩余范围仍需逐项验收。保持 in-progress，不归档或宣称完整完成。
Rustfmt、文档结构（821 篇）、diff 及尺寸门禁通过；2012 个手写 Rust 文件中仍有39个历史
超限文件，本补片未增加尺寸例外。旧输入 `8db23df7` 的双宿主 Check／Clippy 已通过，
[Linux 行为作业](https://github.com/Halckon/Koven/actions/runs/40936020064/job/123672278781)
为2486 passed、5 failed、0 ignored：四项 UByte 夹具类型错误和一项 nullable String 读取
MissingFact，均对应本补片本地已通过的用例。后续集成门禁被跳过，不能据此声称远端通过。

### 公开矩阵与 String 字段 receiver（2026-10-30）

公开 CLI 复用真实标准源，在两种模式各执行 check、build、直接运行及 CLI run：新增5组合法
输入逐字节核对（空串、ASCII、中文、多字节／NUL、编码宽度边界及 Unicode 上界），17组
非法序列以 Rust `valid_up_to()` 独立计算首错起点；空串与11字节混合串的205对切片端点，
以 Rust scalar 边界及字节区间核对成功输出、InvalidRange 优先级和 NotScalarBoundary。
该矩阵不是全部 Unicode scalar／全部字节序列的穷举。

另一条公开用例先取得真实 check 成功、build UnsupportedNode 的失败；隔离后确认
`holder.text.toBytes()` 是缺口，临时输入、Result 的函数提前返回和容器持有已经可运行。
修复复用已有 owned 单层字段 projection／place 校验，对 String shared receiver 生成 loan，
避免 MoveOnly 字段 Read；receiver 帧在参数求值前登记父 root，保留 sibling replacement
拒绝。字段借用 helper 抽取后，原实参路径仍登记同一 root。未增加字段布局或语言语义。

| 本地检查（LLVM 21、独立 target、offline、串行） | 实际结果 |
|---|---|
| `cargo test -p lang-cli --test native_cli text_bytes` | 4 passed、0 failed、0 ignored；两模式公开矩阵及所有权可达性 |
| `cargo test -p lang-frontend --test type_text_extension` | 首次9 passed、1 failed；修正旧 UByte 夹具 `0`→`0u` 后10 passed、0 failed、0 ignored |
| `cargo test -p lang-codegen --lib public_text_field_receiver` | 3 passed、0 failed、0 ignored；计数、精确冲突与既有参数 return 拒绝 |
| `cargo test -p lang-codegen --lib unit_field` | 25 passed、0 failed、0 ignored |
| `cargo test -p lang-codegen --lib unit_lower_enum_tests` | 14 passed、0 failed、0 ignored |
| `cargo test -p lang-codegen --lib text_` | 19 passed、0 failed、0 ignored |
| `cargo clippy -p lang-codegen -p lang-cli --all-targets -- -D warnings` | 通过 |

计数用例覆盖两次 Group 字段 receiver 与后续普通 if 实参、两条 Result 返回路径、Array
持有两个成功 String payload：11次分配、11次逐活跃指针释放、无残留；未指定精确释放顺序。
旧 decode 的独立副本 `[1,0]` 释放顺序仍保留。独立复审核对实现、205对端点 oracle、
11次分配构成与 helper 抽取，未发现确认的生产缺陷。

计数试验也暴露原 receiver control-prefix 门禁：后续实参直接 return 仍在整个 call 处拒绝，
未进入字段借用逻辑；已保留精确拒绝回归，不能把普通 if 实参或 Result 函数返回混称为这项
能力通过。泛型／嵌套字段、Borrow 参数字段及所有分支直接 return 等剩余边界未由本片解决。
双宿主最终 head CI、完整生命周期矩阵与其余 Spec 验收仍未完成，不归档。

针对独立复审指出的 guard 假阳性风险，差分试验仅临时清空新 receiver frame 的父 root
登记：原精确拒绝测试变为失败，实际错误由 UnsupportedNode 变为 InvalidSsa，说明没有被
其他同 span 的准入门槛掩盖。试验后逐字节恢复生产文件；突变版本不提交、不作为通过证据。
恢复后同一 guard 复跑1 passed、0 failed、0 ignored，独立复审核对恢复文件摘要及文档边界。
Rustfmt、diff、文档结构（821篇）和尺寸门禁通过；2014个手写 Rust 文件中39个历史超限，
本片未增加尺寸例外。

### 副本生命周期与全分支返回（2026-10-30）

真实标准 API 的新增计数测试以原 String→字节副本→两次 decodeUtf8 建立4次独立分配：
先把副本首字节改为 X，原串仍输出 A；再把输入改为 Y，第一次解码结果仍输出 X，第二次
输出 Y，均保留多字节与 NUL。复用逐指针计数器，在第三次分配前额外检查源 clone 已释放、
数组仍存活，补足此前仅有相对释放顺序的时间证据。该测试1 passed、0 failed、0 ignored。

全分支返回的 owned enum statement-when 回归先取得 MissingFact（0 passed、1 failed），
原因是 Unit-typed statement 被错误赋予正常未匹配出口。前端本已计算 source-qualified
`expression_falls_through`，现将其保留到最终 typed product，并由后端消费明确 false；
未匹配 tagged 尾边复用既有内部不变量 Abort。未知事实不被当作不继续，合法分支出口不删除，
不在后端重算穷尽性。独立审查核对 producer、trial 回滚、常量重检查、事实身份与清理，
未发现确认缺陷；`bodies.rs` 仅增长3行至1379，沿用既有尺寸上限。

前端事实测试核对两个源中相同局部表达式 ID 的 Unit when 分别继续／不继续，并反转输入
顺序与复制 product；修正夹具初始 ID 不同及包路径不匹配后1 passed、0 failed、0 ignored。
新 native 用例覆盖全部分支返回与非穷尽 when 正常落空两类行为，逐指针核对两次分配／
释放，1 passed、0 failed、0 ignored。此证据闭合前文登记的全分支返回缺口；receiver
后续实参直接 return 是另一入口边界，仍未由本次修复开放。

最终本地验证（LLVM 21、独立 target、offline 串行）：

| 命令 | 实际结果 |
|---|---|
| `cargo test -p lang-cli --test native_cli text_bytes` | 5 passed、0 failed、0 ignored；含两种公开模式的独立副本及 Ok／Err 全返回 |
| `cargo test -p lang-frontend --test multifile_type_checking` | 154 passed、0 failed、0 ignored |
| `cargo test -p lang-codegen --lib unit_lower_enum_tests` | 15 passed、0 failed、0 ignored |
| `cargo check --workspace --all-targets` | 通过 |
| `cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --all-targets -- -D warnings` | 通过 |

本片不替代最终 head 双宿主 CI 和 Spec 逐项完成审计，状态保持 in-progress。

### 错误返回与混合容器清理补验（2026-10-30）

真实标准源的错误返回计数用例覆盖临时 String→toBytes、修改字节后 decodeUtf8 返回 Err，
以及临时 String 的非法 scalar 边界 sliceBytes 返回 Err：两次 clone 加一个 Array 共3次
分配，错误分类／offset／输出准确，逐活跃指针释放且无残留，没有成功 String 的额外分配。
该证据未指定释放时刻／顺序，不代替直接临时 Array 实参或用户 when Err→return 的覆盖。
混合容器用例由合法／非法 slice 生成 Array<Result<String, TextError>>，核对一个数组、
两个临时 clone 和一个成功 slice 共4次分配与释放；它只检查容器 size 和析构，不宣称
已读取容器元素的 tag／payload。slice 内容与错误分类由前述公开矩阵另行核对。
两条定向 native 测试分别1 passed、0 failed、0 ignored，使用同一 LLVM 21／offline target。
独立静态复核确认分配构成、计数器约束及上述边界，未发现本补测的阻断问题。

验收审计确认第2节的“两前端入口不得出现准入分歧”仍未满足：旧 check_types 只有一个
ParsedFile／NameResolution，名称入口不展开 import；外部类型环境没有跨源 nominal 身份，
旧 text_signature_type 不产生 TextResult，故不能授权 sliceBytes 的真实 Result 结果。
unit 的 canonical Result／授权 TextError 路径及两种 CLI 已有运行证据，但不替代旧接口。
不能用同名 enum、拼接源码或按名称识别绕过此边界；需要明确的跨源输入适配／共用前端
方案后继续实现，本 Spec 保持 in-progress，未降低双入口验收要求。

### Map.remove String 借用回归（2026-10-30）

输入 `a92400b44fbff0351c3c6690561ac8987e9b887b` 的双宿主 Check／Clippy 通过，
[Linux 行为作业](https://github.com/Halckon/Koven/actions/runs/40940011309/job/123685488731)
为2486 passed、11 failed、0 ignored，失败集中在既有 owned_map_borrow 的 String 路径；
下游集成／sanitizer／资源生成门禁被跳过，不能算通过。macOS 同输入仍在执行。
本地原 `owned_map_borrow_single_string_plain` 复现 MissingFact 后，确认新增 nullable String
入口错误接管了 Map.remove 的已注册 `[Boolean, StringOwner]` presence wrapper。
修复先核对 String inner 和当前 owner/storage 身份，再仅对 `map_results[storage] == inner`
退回既有 Map reader；该 reader 继续验证 remove 来源。普通 InlineNullable String 的 niche
与错误存储检查保持不变，不按 aggregate 名称或相似布局授予资格。
独立审查指出最初“所有非 inline 都退回”过宽；中间按 NullableHandle 收窄的版本仍失败，
经真实表示与注册代码核对后改为上述精确注册身份。最终 `owned_map_borrow` 全套本地
23 passed、0 failed、0 ignored；不以先前宽版本或失败中间版代替最终证据。
nullable_string 邻接回归5 passed、0 failed、0 ignored；严格 codegen all-targets Clippy、
Rustfmt 与821篇文档结构检查通过。最终 head 双宿主验收仍待完成。

### 只读取 tag 的 Result 早退与主体清理（2026-10-30）

新增真实 decodeUtf8 临时 Array 用例在 `when ((result)) { is Ok -> return 1;
is Err -> return 0 }` 先取得 UnsupportedNode：前端已经发布 Named subject 的
AfterExpression 清理事实，原 named enum 准入刻意拒绝该形状。
修复复用独立 enum type-test 的 Group operand 链、tag 读取与比较；仅 named owner、
已有主体清理事实且全部条件为静态 type-test 时，先求值一次并保存 tag，再逐点消费
原清理事实，后续 CFG 使用 Copyable tag。没有清理事实时仍保留原 owner carry；临时
enum subject 及非静态条件不因此开放，不重算前端 liveness，不推迟已确定的析构点。
旧 named subject 拒绝回归改为正向 SSA／LLVM：同一入口块内必须只有一次 tag 读取与
一次该 owner 的 Drop，并按 block.instructions 的真实执行顺序核对读取在前、析构在后。
普通／Grouped make() 的临时 enum 仍有明确拒绝回归。

真实标准 API 的计数用例同时执行有效／无效解码、穷尽早退、`!is Err` 与正常落空：
四个临时 Array 加两个成功 String 结果共6次分配，全部逐指针释放；1 passed、0 failed、
0 ignored。独立静态复核确认身份、Group 清理顺序、tag 的跨块使用与旧 type-test 行为；
指出测试最初仅比较指令 arena 索引，已修正为同块实际执行顺序，复核通过。
本地 enum lowering15项、独立 enum regression8项、text_23项均通过且无忽略。
公开 CLI text_bytes 全套5项通过（单文件／project 各 check、build、直接运行及 CLI run）；
独立 type-test 最后使用清理1项与共享 when 邻接7项通过，均0 failed、0 ignored。
codegen／CLI all-targets 严格 Clippy、Rustfmt、文档与 diff 检查通过；本片仍不替代最终
head 官方双宿主 CI，也未关闭前述旧 raw 前端入口合同待决项。

### 文本 Borrow receiver 的实参控制退出（2026-10-30）

此前登记的 `holder.text.checkedPlus(if (...) return else ...)` 拒绝回归改为真实动态
true／false 正向测试，先取得调用处 UnsupportedNode，再仅为 canonical text_extension
绑定的 String Borrow expression receiver 开放现有 direct-prefix 路径；绑定 declaration
与 receiver 类型必须一致，Owned 结果、普通实参合同和已规划调用路由检查继续执行。
实际 receiver 仍经原事实检查／loan 建立／pending 帧登记，控制退出结束本次创建的 loan
后消费原 owner 清理事实；不新增 loan 或析构算法，不授予普通 receiver／Inout／borrow
结果或字段实参新的资格。独立静态审查核对完整帧链，未发现确认的生产缺陷。

| 实际标准 API native 用例 | 动态证据 |
|---|---|
| 字段 receiver 的正常调用与实参 return | 2个Holder、2个字段clone、1个成功连接，共5次分配／逐指针释放 |
| 命名值／临时值／incoming Borrow 的取消与提交 | 两组各3次，caller共享clone与一次成功连接2次，共8次分配／释放，caller后续可读 |
| 字段 receiver 的 break／continue／正常路径 | 3个Holder及clone、1个成功连接，共7次分配／释放 |
| sliceBytes 第一实参先求值、第二实参 return／正常 | 第一实参每次恰执行一次；receiver存储4次与成功slice1次，共5次分配／释放 |

这些计数及既有公开 API 回归合计 `public_text_` 11 passed、0 failed、0 ignored。
公开 CLI text_bytes6项通过且无忽略，含单文件／project 的真实check、build、直接运行及
CLI run；新用例覆盖 return、break、continue、正常提交和先前实参求值。

incoming 用例初版在后续 `if (joined != null) println(joined)` 失败，已隔离为无控制前缀
也会发生的旧 nullable-proof carrier 边界：当前只接受入口 Boolean loan，额外 String
入参借用使 payload view 准入拒绝。保留精确 nullable-if UnsupportedNode 的独立反例；
本片用非空状态、callee／caller输入后续读取和分配释放核对前缀职责，不把 payload view
标记为通过，不放宽 while-proof 门槛。该能力仍需后续处理，Spec不因此宣称整体完成。
最终邻接验证：ordinary_direct_prefix3项通过（含12种取消／提交组合与普通receiver等精确
拒绝）；text_27项通过，均无失败或忽略。codegen／CLI all-targets严格Clippy、Rustfmt、
821篇文档结构与diff检查通过；最终双宿主CI尚待完成。

### incoming String 借用与 nullable payload（2026-10-30）

基于 `1fcdc9668ef7516b9b4a5dc3d6253b59e28ed7a9` 中精确断言 nullable-if
UnsupportedNode 的真实标准源反例，补齐直接 checkedPlus 结果的非空借用读取。
复用 named loan 的 CFG 重绑定，仅从实际入口 Shared(StringOwner) 参数登记 root 资格；
String If 的建立、同步 root-proof 调用与退休同时核对当前 loan 类型和该资格。
其他 carrier 限制不变，While／Heap／Rc 不取得此例外，入参借用不由结果 proof 结束。

本机 LLVM 21.1.8／offline target 的 `cargo test -p lang-codegen --lib text_` 为
28 passed、0 failed、0 ignored：直接结果的重复读取、正反 null 比较、owned String?
参数的 null／非空边、Boolean CFG 重绑定、源函数 Borrow 调用及输入后续读取均通过；
两条新增计数用例各2次分配与逐指针释放。前一片 incoming 控制前缀用例恢复实际 payload
输出，取消和正常提交路径均通过。单文件／project 的 `native_cli text_bytes` 7项通过，
包含真实 check、build、直接运行与 CLI run，0 failed、0 ignored。
`nullable_string` 5项及 `while_proof` 3项通过；私有测试从真实入参 fixture 删除资格、
注入 Exclusive／错误target／非入口root，分别证明 gate、调用资格与退休拒绝且不修改
SSA／proof；另断言原 While gate 仍拒绝 incoming String。独立静态复核通过。

扩展探针 `val joined = if (present) { input.checkedPlus("!") } else { null }`
在 value-if 本身仍为 UnsupportedNode，尚未进入本片 nullable payload gate；未将此形状
计作通过。null 路径由 owned String? 参数的独立用例验证。该 value-if 缺口、旧 raw
前端入口合同与最终 head 双宿主 CI 继续开放，Spec 保持 in-progress。
codegen／CLI all-targets 严格 Clippy、Rustfmt、手写 Rust 尺寸与821篇文档结构门禁通过。

### String? 控制表达式结果交付（2026-10-30）

基于 `2cb47e0aeb4fb652ff56577fec865ec65efcc517`，动态
`val joined = if (present) { input.checkedPlus("!") } else { null }` 首先在控制结果
准入处 UnsupportedNode；开放精确 String? niche 表示后，null 尾部又因已发布的 Nothing?
没有运行时存储而 MissingFact。修复消费前端已经确定的控制结果类型，不重新计算 join：
普通 String? owner 复用原 transfer，String→String? 复用既有 owned 适配并防止双转移，
literal／Group Nothing? null 在最终 String? 表示中物化。局部尾语句适配器复用共享
statement core，保留 prefix 求值／退出、Group 内到外 AfterExpression、tail／body
AfterStatement 及 BranchExit 顺序。已有具体 String? null 仍走原 lowering 与 temporary 转移。

仅靠 String 与 null 推导、没有 nullable 签名或调用的 when 另暴露类型未注册的拒绝；
body planning 现为真实出现的具体 String? 注册既有 inline 表示。已注册 Map result 身份
优先复用，不改变表示选择顺序，不宣称解决 Map 与普通 String? 的表示组合边界。
三个真实标准源 native 用例分别核对3、11、4次分配的逐指针释放，覆盖动态 if 两边、
带局部 clone 的 Group null、已有 owner 的 if／when 选择与未选结果清理、String 包装、
正常／提前返回，以及 null 分支 prefix return。初版 early 探针仅有 return／null、没有
类型注解时推导 Nothing?，在 return 类型匹配即失败；已显式标注 String?，不伪称该原形状通过。
独立审查核对资格、类型注册顺序、交付、单／多出口合流及清理顺序，未发现新增缺陷。

literal／Group null 的适配不覆盖尾部为内层 Nothing? 控制表达式的组合；该边界仍开放。
本片也不关闭旧 raw 前端入口合同与最终 head 双宿主 CI，Spec 保持 in-progress。

本机 LLVM21.1.8／offline target 的 text_31项、共享 control-result 1项及 when 7项通过，
均无失败或忽略。扩大到 nullable 的首轮为167 passed、1 failed、0 ignored：旧
no-map nullable-control 夹具要求独立 nullableValue 工厂在 value-if 拒绝，本片使其成功。
逐根核对后，工厂现要求原函数身份、SSA与LLVM成功；updatingOperand 仍精确拒绝
`nullableValue(item) != null`，该临时比较与迭代组合能力未开放。basic／constant 两条
路径同步将旧 factory 行范围拒绝改为实际比较的精确span，保留所有原frontend/provider/
drop/exit action断言。相关 map_operand_last_use_ 全套最终16 passed、0 failed、0 ignored；
其余167项的生产输入未再改变，复用原通过结果，不将旧失败批次改写为168项一次全绿。
公开CLI text_bytes最终8项通过，0 failed、0 ignored；codegen／CLI all-targets严格Clippy、
Rustfmt、手写Rust尺寸、821篇文档结构与diff检查通过。架构入口保留能力摘要与详细记录链接。

### 嵌套 Nothing? 控制尾值（2026-10-30）

基于 `33612b7468b62b974863e4ffa9b38773f00b81b4`，真实标准源的外层 String?
value-if、内层仅返回 null 的 if 首先取得 UnsupportedNode。修复以显式 ControlResult
传递源 control 身份、是否要求结果及精确 String? 目标表示；typed 为 Nothing? 时才可
接受外层目标，不重新计算 join、不改写 typed facts、不引入隐式上下文。
分支入口验证 control 身份，内层 if／when 复用原 conditional／when CFG；透明 Group
逐层核 typed/copyability 与原 nullable guard，按原点消费 AfterExpression，prefix／tail／
body 仍由 statement core 顺序执行。普通结果与 dedicated nullable-subject when 保持原合同。

两个 native 用例各4次分配并逐指针释放，覆盖动态嵌套 if、Boolean when 双臂及合并单臂、
subjectless when 的有副作用条件、Group null、局部 clone 和 prefix return；完整输出证明
实际条件与分支求值次数。计数器不证明释放先后；清理顺序由代码与独立静态复核核对。
prefix return 是尾值前退出的证据，不冒充整个 contextual tail 静态 Diverged 的独立覆盖。
私有 guard 从真实 frontend/ownership/SSA fixture 出发，拒绝无 context 的 Nothing?、
错误storage／语义目标、向非Nothing?强加目标，以及在创建CFG前拒绝错误control身份；
Function全量相等证明该身份错误不发出指令。两项native及该guard均通过，无失败或忽略。
独立full-pass核对结果身份、原guard、CFG合流、Group与statement清理，未发现新增缺陷。

本片不提供独立 Nothing? 局部存储、名字尾值或任意 nullable-subject 结果转换；旧 raw
前端入口合同与最终 head 双宿主 CI 仍待完成，Spec 保持 in-progress。
本机LLVM21.1.8／offline target 串行验证：text_33项、共享control-result 1项、when 7项、
nullable 169项全部通过，均0 failed、0 ignored；本轮nullable是完整新批次，不复用前片失败批次。
公开CLI `native_cli text_bytes` 9项通过，0 failed、0 ignored；codegen／CLI all-targets
严格Clippy通过，手写Rust尺寸门禁通过（2018文件、39项既有超限，无例外增长）。

## 7. 最终验收索引（进行中）

以下按第4节核对当前源码与已有动态记录；历史小节保留当时失败，不用后续修复改写。
下述历史 CI 输入为 `14eb8dbb487a621086d236e65ddd8ff0888b836c`。局部通过不等于本 Spec
完成；本地同输入的完整 codegen 库测试在取得下述双宿主结果后主动取消（exit130），
不计作通过，保留独立 target 验证后续 receiver 修复。
[该输入双宿主 CI](https://github.com/Halckon/Koven/actions/runs/40951958115)的 Check & Clippy
均通过；codegen 库测试 Linux 2513 passed／0 ignored，macOS 2512 passed／1 ignored，
均无失败。两宿主随后在 CLI `unit_single_entry_uses_original_user_source_after_standard_sorting`
失败：已加载 text 标准源，旧断言仍要求总数3，实际为4。测试改为精确核对 ranges／result／
text／用户源四个身份及顺序，保留后续原用户入口选择断言；本地 `unit_build::tests` 两项
通过、无忽略，修复独立提交为 `06e80e65`。
因此该轮 CI 整体失败，下游集成／sanitizer／preview 未完成；editor lexical 按文件过滤跳过。

| 验收项 | 对应测试目标／过滤器与证据 | 当前判定 |
|---|---|---|
| 来源与导入 | frontend `type_text_extension`：精确 SourceMap 身份、伪造 package/path、alias、遮蔽；CLI `text_bytes` 的未导入／非授权原语拒绝 | 已有局部动态通过；最终 CI 待完成 |
| 扩展签名 | `type_text_extension`：receiver、Borrow、Owned、carrier/from 拒绝及 canonical Result／TextError 身份 | unit 路径已有证据；旧 raw API 的合同待决定 |
| 字节长度与复制 | CLI `public_text_roundtrips_every_byte_and_classifies_utf8_and_slice_boundaries`；codegen `public_text_copies_survive_source_drop_and_input_mutation` | 真实字节、源释放后使用及修改独立性已有动态证据 |
| 严格解码与错误偏移 | CLI 同一矩阵的17类非法输入与独立 Rust oracle；`utf8_error_offset_native_matches_strict_sequence_boundaries` | 已有局部动态通过；不以字符数替代字节偏移 |
| 字节切片 | CLI 同一矩阵的205组端点组合，核范围优先级、scalar 边界及空切片 | 已有局部动态通过 |
| 可恢复连接 | `standard_checked_plus_returns_null_only_for_length_overflow_and_aborts_on_oom`；公开 CLI 左右各一次求值与结果输出 | 合成上限／OOM 与正常小输入分别验证；不声称 GB 成功复制 |
| 所有权与控制流 | codegen `text_` 49项与 CLI `text_bytes` 17项；前述逐指针释放、字段／临时／incoming Borrow、return／break／continue、nullable 控制结果及直接返回记录 | 已覆盖记录中的具体形状；String If 的独立owner与已有proof根交付已有动态证据；纯根return已接入原非空事实；实参内移动已借用receiver根由L0135拒绝，其他If退出仍限已记录形状 |
| 公共入口 | `native_cli text_bytes` 对单文件／project 各执行 check、build 后直接运行及 CLI run | 17项通过、无忽略；不替代旧 raw API 的跨源合同 |
| 回归与平台 | 历史输入完整 codegen 库测试、官方双宿主 CI、独立复核、Clippy／尺寸／文档门禁 | 独立复核及局部门禁已通过；修复后的最终双宿主 CI 待完成，暂不归档 |

Guide02 与 accepted ADR-0031 已要求生产单文件／project 共用 unit 管线。第2节“两前端
入口”的旧 raw API 解读与该生产入口范围不同，已请求明确合同；决定前保持原要求，
不新增第二套生产 fallback，也不以两种 CLI 通过推定旧 raw API 已支持跨源 Result。

整体独立复核另发现实际公开组合缺口：`checkedPlus` 结果在 `if (joined != null)` 内继续
调用 `joined.byteLength()`，当前 CLI check 成功但 build 报 InvalidSsa。首次探针误用
`println(Int)` 而在前端失败；改为长度比较后才确认此 lowering 失败。receiver facts 尚未
参与 String nullable proof 的 witness，receiver consumer 也未使用已证明非空的 payload loan。
修复令 receiver witness 与普通参数共同复用原根 proof 验证；仅 canonical 文本扩展的
Borrow String receiver 取得当前 If loan，调用不把父 proof 登记为新建 loan。准入复用原
source-call route／实参合同，纯文本 StringLiteral 可在 String If proof 内求值，插值仍拒绝。
普通 Result／Heap／While proof 的原 gate 不因此放宽。

独立 target 的 `public_text_nullable_` 为6 passed、0 failed、0 ignored：新增重复／Group
receiver 读取与仅一次最后使用各1次分配／释放；toBytes、sliceBytes 和再次 checkedPlus
组合共6次分配／逐指针释放，并验证 slice 与连接内容。计数不单独证明释放时点或顺序，
CallReturn 退休由独立静态审查核对。夹具曾漏 package／native entry、误用 Result.value，
均已按真实资产与相邻 helper 修正；这些中间失败不计作生产行为反例。正确组合夹具曾在
checkedPlus 的纯文本实参处 UnsupportedNode，放行上述静态字面量后通过。
独立复核覆盖 canonical 身份、NonNullUse／Group 链、父 proof 归属、receiver 最后使用
的 CallReturn 清理与字面量限制，未发现新增确认缺陷。

公开 CLI `native_cli text_bytes` 10项通过、0 failed、0 ignored，覆盖两模式的实际check、
build后直接运行及CLI run。nullable 172项、while-proof 3项、text_ 36项全部通过且无忽略；
codegen／CLI all-targets严格Clippy、Rustfmt、尺寸门禁（2019文件、39项历史超限）通过。
实参控制退出的 live If proof 路径尚未开放，
必须继续验证／处理，不能将正常调用与调用后 return 的成功冒充参数求值期间 return。
修复后的现有CLI探针 `joined.checkedPlus(if (stop) { return } else { "!" })` 在真实非空
分支内 check 成功、build 仍为 UnsupportedNode；尚未将这一路径纳入通过计数。

### 非空文本 receiver 的参数 return（2026-10-30）

基于 `344ea7a00d43593f6a086c9048dd762dcad5d87b`，将上面的有效CLI反例转成真实标准源
native计数用例，先在 `return` 精确取得 UnsupportedNode，再修复有界取消接线。
资格同时核对 String If proof、canonical 文本调用、receiver／argument 两帧、当前 receiver
槽与父 proof 的同一 loan、返回表达式确在实参内，以及 Unit／Copyable 返回值。loop、thunk、
iteration cleanup 与其他 carrier 保留原 gate；此资格检查不生成 SSA 或 cleanup。

仍先执行原 `end_pending_call_loans`，随后移除两层已取消帧的记录，再按原 ControlTransfer
drop 的位置退休父 proof 并释放 owner；不把父 loan 当作调用新建 loan 提前结束，也不合成
新的析构事实。终止边不进入合流，正常边恢复独立的 pending 状态；返回前若原事实未清空
proof 则拒绝发布。独立 full-pass 核对帧取消、CFG恢复、返回值求值和清理顺序，未发现
确认缺陷，并要求补齐双臂 return 用例，已加入。

`text_copy_tests::nullable_return` 4 passed、0 failed、0 ignored：单臂取消／正常提交共3次
分配，双臂取消只有两个 joined owner；另一用例先求值 sliceBytes 首个参数，再从第二参数
返回实际 seen 值，incoming String 与 caller clone 后续仍可读，共4次分配。均逐指针核对
释放和完整输出，不单凭计数声称具体释放时刻。另以精确源码 span 保留非参数 live-If return
与 Owned String return 的拒绝；这两个边界尚未解决，不代表语言不允许。
公开CLI `native_cli text_bytes` 11项、codegen `text_` 40项、`ordinary_direct_prefix` 3项、
`nullable` 176项、`while_proof` 3项全部通过，0 failed、0 ignored（各过滤集合有重叠）。
codegen／CLI all-targets严格Clippy、Rustfmt、文档结构与diff检查通过；尺寸门禁2021文件、
39项历史超限通过，未新增例外。新测试归入 nullable_return 子模块，复用原标准源／计数
helper；不改写前端事实或复制标准 API 算法。本片双宿主全套CI尚待新提交触发与验收。

### String If 的直接 Unit／Copyable return（2026-10-30）

基于 `243861fb0ac09fe65dd085d9a99023bf081cb532`，真实标准源 native 在非实参位置的
`return`（span 179..185）先取得 UnsupportedNode。复用上片的 String If／实际 Return／
Unit或Copyable资格，允许无 pending call frame 且无 pending operand 的直接返回；有帧时
仍必须满足原 canonical 文本实参两帧合同。loop、thunk、iteration、其他carrier gate保持。
返回值仍先求值，再消费原 ControlTransfer drop；没有新增析构事实或提前结束父view。

独立full-pass核对共同身份检查、原参数取消、CFG分支恢复及proof退休，未发现确认缺陷。
按复核建议将Int返回改成 `return joined.byteLength()`，以真实view读取验证求值先于清理。
Unit提前退出与正常继续、Copyable返回值、caller输入继续使用共5次分配，完整stdout与逐
指针释放通过。另覆盖动态null／非空与双臂返回的四组合，两臂均从joined读取byteLength
后形成返回值，确认return准入时view仍live；参数取消的原3项回归保持。
直接Owned拒绝夹具曾因正常路径不再使用joined而在return前已ASAP退休proof，错误期望
拒绝导致测试失败；已让正常路径继续读取joined，精确验证仍live的Owned返回边界，未改
生产代码迎合错误夹具。修正后的 `text_copy_tests::nullable_return` 6项通过，0 failed、
0 ignored，双臂读view加强后的最终6项复跑也全部通过。公开CLI `native_cli text_bytes`
12项、codegen `text_` 42项、`nullable` 178项、`while_proof` 3项全部通过，无失败或忽略；
各过滤集合有重叠，text_运行后的双臂测试加强由最终nullable与6项复跑覆盖。
codegen／CLI all-targets严格Clippy、Rustfmt、821篇文档结构与diff检查通过；尺寸门禁
2021文件、39项历史超限通过，未新增例外。官方最终head双宿主CI尚待新提交触发与验收，
live-proof Owned返回及旧raw前端合同仍未关闭，不归档。

### String If 的独立 owner return（2026-10-30）

基于 `91e6bc667ca6bb2e5b463eb80ee10d3bac60d064`，实际分配的独立String在直接return与
文本实参return处先复现UnsupportedNode（首个span 196..209）。原返回流水线已经负责
owner转移、nullable wrap、调用loan取消及ControlTransfer drop，因此只将共同返回资格
扩展到具体类型已知的MoveOnly，不新增transfer、drop或loan事实；Unknown／Error不放行。
返回操作数继续逐节点接受原gate，收窄proof根的直接String／String?返回仍精确拒绝，
嵌套返回也不能绕过take_owned_binding对live proof根的保护。

独立full-pass未发现确认缺陷，覆盖泛型具体类型、绑定／临时owner交付、wrap单次消费、
pending帧取消顺序及嵌套表达式门禁。按复核补充动态String返回String?的直接／参数两路，
由调用方实际读取内容并逐指针验证释放；4次clone、4次joined、1次正常调用结果共9次分配。
另有exact String返回9次、literal nullable wrap 5次，以及Array／Result独立owner返回9次
分配（2个Array buffer、2个slice buffer、4个joined、1个正常调用结果），均核完整输出。
Array夹具初次因UByte与UInt字面量比较类型不符而失败，已改成显式UByte常量后重跑，
未改生产语义。`text_copy_tests::nullable_return` 10 passed、0 failed、0 ignored。
公开CLI `native_cli text_bytes` 14项、codegen `text_` 46项、`ordinary_direct_prefix` 3项、
`nullable` 182项、`while_proof` 3项全部通过，0 failed、0 ignored（过滤集合有重叠）。
codegen／CLI all-targets严格Clippy、Rustfmt、821篇文档结构与diff检查通过；尺寸门禁
2021文件、39项历史超限通过，未新增例外。最终head双宿主CI尚待新提交触发与验收；
收窄proof根的owner交付与旧raw前端合同仍未关闭，不归档。


### String If 已有 proof 根的 owner return（2026-10-30）

基于 `b2d3c30aac2604fcc171ac92d2dd99284558ae68`，将原根返回拒绝用例改为真实标准源
native成功条件，先取得UnsupportedNode，再复用原owner返回协议。无pending槽／调用帧时，
核对当前binding、非空事实、nullable表示与原ControlTransfer drop；Name／Group的原清理点
复用既有take preflight。返回String消费NullableTake，返回String?结束view并保留nullable
owner，随后由原transfer移除binding，不生成第二份owner或额外drop事实。

原NullableTake operation只识别birth LoanId，拒绝真实CFG运输后的view。新增配对追溯同时
沿每条前驱回溯owner与proof，要求所有分支保持配对，且每项循环义务可到达真实birth；不能
用相同origin集合代替逐边配对。固定配对diamond／有锚定循环走完整verifier；同时置换正例
仅证明local operation合同，不声称现有全局alias分析接受。交叉配对负例两侧确有相同origins，
另以无birth的独立SCC连入合法join，验证不能借相邻birth蒙混通过。

已有native用例通过：Name／Group、String／String?、动态null／非空及两条return边，共4次
分配，调用方实际读取返回内容并逐指针验证释放。新增private guard在真实own String?参数
baseline上注入9类错误，1项测试通过、0 failed、0 ignored，确认失败前无Take／BorrowEnd或
状态突变。原guard源码只println另一个参数，没有根借用witness，先在SSA ReturnType失败；
这揭示无先行借用的纯根return尚未接入，不能作为本片成功证据。最终baseline保留根的真实
借用和动态返回边；AST遍历初次误选嵌套If，修正为实际外层nullable控制后通过。
独立full-pass已核验配对、SCC与最终guard测试，未发现阻塞问题。扩展text_首次45通过、
1失败：旧owned参数return拒绝用例已获支持。保留其原entry源码，改为完整SSA/native正例，
动态clone／null两路返回共1次分配，核对完整stdout；nested／prefix拒绝保持。独立复核确认
替代范围，更新后的text_ 47项通过，无失败或忽略。公开CLI文本15项与operation合同10项
也通过、无忽略；共享nullable 187项、while_proof 4项及codegen／CLI all-targets严格
Clippy通过，0 failed、0 ignored（过滤集合有重叠）。Rustfmt、821篇文档结构、diff检查与
尺寸门禁通过；2024个Rust文件、39项历史超限，未新增例外。pending文本实参内
返回借用根仍拒绝，旧raw前端合同与最终双宿主CI亦待关闭，Spec不归档。

### Result String 探针预期升级（2026-10-30）

官方 [CI 40960664748](https://github.com/Halckon/Koven/actions/runs/40960664748)
在head `b2d3c30aac2604fcc171ac92d2dd99284558ae68` 的双宿主Check／Clippy通过后，
Targeted Tests均在conformance阶段因 `p16b_result_string` unexpected_pass失败；后续
sanitizer／generated-resource／preview未取得成功证据，不能将push工作流成功替代全套验收。

探针源码未变：`parse(1)`选择 `Result.Ok("good")`，穷尽when读取success并输出一次。
本地先复现旧预期unexpected_pass；single／project均退出0、stderr为空、stdout严格为
5字节 `good\n`。该本地证据使用本片构建的binary（SHA-256
`5d43db09a6c07e95ac5f8e6454684c56501e36e80bdf9db52f25c16f92413404`），
不冒称原b2提交的本地验证。独立复核确认语义推导后，仅将此探针升级为run_ok，保持原源码
hash与历史baseline，要求精确输出；N08与后缀?探针仍未完成。

同步初始化override、推导与blocker映射，并由现有renderer重生ORACLE_AUDIT；未改通用
判定算法。脚本自检初次因新增通过项的旧统计断言失败，仅同步32项升级、16项未实现与
16类Spec溯源后，12项全部通过。单项公开门禁1/1通过；完整公开门禁通过：138/154探针
能力通过（121 run、14 diagnostic、3 abort），其余16探针及6验收程序为已知未实现，
不是成功覆盖。regression／unexpected_pass／wrong_output／mode_mismatch／internal_error
均为0。此结果绑定930bdbad生产输入与上述binary；最终提交的双宿主CI仍须另行验收。


### 无先行借用的 String 根 return（2026-10-30）

基于 `6ca8925aea6a208c1cd0440f2831e4d08048cd1a`，真实标准源正例先复现InvalidSsa：
非空分支没有loan／receiver使用时未建立String proof，直接返回不能正确交付。现在以分支
内实际Name／Group Return的source-qualified非空使用事实作为另一witness，要求同一根及
declared／narrowed类型；复用既有enclosing_lambda排除嵌套callable。实际take、transfer、
drop仍走上片原协议，没有增加第二套清理。

初步接入后，双臂直接return的If仍被result_required gate跳过，产生对nullable owner再次
NullableWrap的operation合同错误。其typed类型为Nothing，没有正常结果；仅为String在
该类型时准入proof，保留原ControlResult及两臂Diverged处理。Rc／Heap／Map的gate未放宽。
初始native正例1项通过，0 failed、0 ignored：own参数／局部checkedPlus、String／String?、
反向null条件else与真实返回内容共3次分配。随后加入非空分支内nested If双返回、null与stop
四组合，最终1项native测试通过、无失败或忽略；5次分配、完整stdout／逐指针释放均通过。
独立full-pass两轮核对源码身份、Nothing准入、lambda边界及新增组合，未发现阻断问题。
公开CLI 16项、text_ 48项、nullable 188项、while_proof 4项均通过，0 failed、0 ignored
（过滤集合有重叠）；codegen／CLI all-targets严格Clippy、Rustfmt、821篇文档结构、diff
与尺寸门禁通过。2024个Rust文件、39项历史超限，未新增例外。最终双宿主CI仍待验收。


本轮另更正前文对pending receiver根返回的待办分类：实际公共源码
`joined.checkedPlus(if (stop) { return joined } else { "!" })` 在single／project两种
`check`均以L0135拒绝，span精确指向被移动的joined并标出receiver loan起点，未进入native。
这符合Guide10调用期loan在后续实参求值期间已有效的合同，应保留拒绝而非实现绕过；
前文“未接入”的表述不能当作已批准扩展清单。本片不修改前端或放宽活动借用冲突。

### 直接兄弟字段 loan 的验收缺口（2026-10-30）

独立终轮复核发现，`holder.text.checkedPlus(replace(&holder.other, "new".clone()))`
此前被负例锁定为 UnsupportedNode，但 Guide10 允许同根不同字段的不重叠借用。当前
`81aafa58` 公开 CLI 的原样源码已通过 check，build 在 lowering 拒绝；这与上节移动
活动 receiver 根的 L0135 不同，属于待修实现缺口，不能据负例通过宣称字段组合完成。

已将该负例改为 native 正例，要求输出旧字段连接结果、保留 text、更新 other，并逐指针
验证五个分配的释放；实际红测仍在 `&holder.other` 处报 UnsupportedNode。另补同父嵌套
replace、共享／独占两种求值方向和两种公开 CLI 模式验收。实现、复核与最终验证待完成。

实现新增独立的直接字段来源证明：从真实 HeapPayloadPlace 出发，经单层 FieldPlace、
BorrowBegin／SharedReborrow 及 CFG 参数传播；必须得到唯一 root、同一父类型和不同字段。
未知入边与无来源循环注入 Unknown 并传播，不能以其它已知入边覆盖。仅 BorrowBegin 和
HeapFieldExchange 的 sibling 冲突使用该证明，全局 overlap、父 owner move/drop、root
exchange 和精确 field exchange 合同不放宽。lowering 移除普通 class 直接字段的旧整父
拦截；enum、nested/generic、whole-root clone、Copyable field read 等既有边界保留。

verifier 红测实际同时报 BorrowConflict 与 OwnerLoanConflict；另三项源码红测均为
UnsupportedNode。初轮 field_exchange 15项与 sibling 31项通过，无失败或忽略；后者包括
共享／独占两顺序、嵌套 exchange、文本 receiver 和参数分支 return 的真实 native，分别
核对原值／新值输出及逐指针释放。直接文本5次分配，分支 true／false 合计8次分配。

扩大的 field_ 回归初轮132项中130通过、2失败、0忽略：两处旧边界矩阵仍期望合法 sibling
组合拒绝。已将三段原样源码转为 SSA／LLVM 正例，其余 nested／generic／inline／参数、
field swap／read／clone 拒绝断言保留。独立 full-pass 两轮核对来源不动点、未知／循环、
父 owner 安全、原样源码迁移及尺寸接线，未发现阻断问题。verify_ownership.rs 从1836至
1841行，仅增5行接线，保持既有1860额度与拆分计划；没有新增尺寸例外。
最终定向验证：`field_` 133项、`verify_ownership` 61项、`text_` 49项、CLI
`native_cli text_bytes` 17项均通过，0 failed、0 ignored；过滤集合有重叠，不相加为唯一
用例数。命令均为 `cargo test --locked --offline -j 2`，codegen 使用 `--lib`，CLI 使用
`--test native_cli`。codegen／CLI `--all-targets -- -D warnings` 严格 Clippy、Rustfmt、
821篇文档结构、diff与尺寸门禁通过；2026个Rust文件中39项历史超限，未新增例外。
本机使用LLVM21；官方最终 head CI 尚待完成，旧raw入口合同仍待决定，不归档。

## 归档裁决（2026-12-17）

- 用户明确确认以 Guide 02 与 accepted ADR-0031（生产单文件与 project 统一走 compilation-unit 管线）关闭第 2 节关于旧 raw 前端 API 的跨源合同待决项；公开 CLI 与 Unit 验收证据已完成，本 Spec 归档为 `done`。

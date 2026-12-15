# 诊断与测试基础设施

> **性质**：当前实现事实 · **状态**：current · **读取时机**：修改 Diagnostic、renderer、fixture 或测试矩阵时 · **唯一真源**：代码、测试和已提交 fixture

## 结构化诊断

`lang_frontend::diagnostic` 拥有语言诊断模型。`DiagnosticCodeCatalog` 校验 `Ldddd` 编号和重复项；
`Diagnostic` 必须包含 severity、已注册 code、单行 message 和主 `Span`，并按生产者顺序保存 label、
note 与 help。

Unit body 诊断的 nullable 类型名递归使用既有 inner 类型名并追加 `?`，不再将外层
`Nullable(UnitTypeId)` Debug 形状作为标签；其他类型名规则、诊断码及 Span 不变。

Unit signature 与 body 的 builtin 非法类型实参诊断 L0082 均保留原类型名位置的
`builtin type declared here` label，primary 仍为第一实参；不改变合法类型或准入资格。
`integer_range_values` 保留 Single 见证并完整比较 raw/final 诊断；其
`builtin_argument_diagnostics` 子模块另锁定 producer 分层、有序 labels 与 source 身份。
本批实现尚未经编译或动态验收，不能据此声明全域诊断等价。

L0088 的 Single 与 Unit 类型入口共用函数体结束范围。真实闭合时标记函数的右花括号；
缺失时标记 EOF 空范围，避免误标最后一个嵌套块的右花括号。返回类型标注保留为关联位置。

`ordered_diagnostics` 先用共同 SourceMap 验证全部 Span，再按 source 名称、范围、severity、code、
message 和 details 建立稳定全序。顺序不依赖 `SourceId`、source 加载顺序或哈希容器迭代。

CLI 提供两个 adapter：

- `diagnostic_renderer` 生成确定性 human 文本；
- `machine_diagnostic_renderer` 生成 versioned JSON Lines，保留 UTF-8 byte range、1-based scalar
  position 和有序 details。

LSP 使用独立 adapter 将 scalar column 转为 UTF-16 range；它不复用 CLI 序列化格式。内部错误、IO
错误和 CLI usage error 不是 `Ldddd` 语言诊断。

对应覆盖位于 frontend 的 `diagnostic_model` integration suite 和 CLI 的
`machine_diagnostic_renderer` 模块测试；命令选择见[开发测试指南](../development/testing.md)。

Phase 2 用宿主授权的内建 Result 声明识别 L0171。语句结果及 Unit lambda 尾值的丢弃
沿分组和 if/when 的结果分支检查。值用途保持原有 expected type 与诊断，见
[SPEC-0570](../archive/specs/0570-result-must-use.md)。

局部结构化解构的源类型为 `Nothing`、其余内建类型、整数字面量、可空类型或函数类型时，compilation-unit
与旧单文件两个检查入口在解构检查中直接报 L0172（primary 为解构 pattern，label 为 initializer），绑定记为错误类型，不再生成 `Destructuring` 推迟原因，
因此不会在最终准入落成 L0165（SPEC-0923/0924）。内建泛型容器、类型参数、enum case 与非 value class
名义类型仍记 `Destructuring` 推迟原因。

## Fixture harness

`crates/lang-frontend/tests/fixtures.rs` 是 Cargo 自动发现的 fixture runner。fixture 位于
`crates/lang-frontend/tests/fixtures/`，按 source、lexer 和 parser 领域分 suite。

- 发现器只接受普通 `.ko` 文件，拒绝 symlink、未知扩展、非 UTF-8 path 和空 suite。
- fail fixture 使用同 stem `.diag` sidecar，逐项锁定 code 与 UTF-8 半开字节范围。
- helper 对同一输入重复运行生产 Lexer/Parser，比较完整公开产物并校验 lexeme 覆盖、唯一 EOF、
  source identity、AST/diagnostic Span 和稳定顺序。
- sidecar 是仓库测试格式，不是公共诊断协议。

Cargo 将该 runner 注册为 `fixtures` integration suite。

## Guide 示例门禁

`guide_litmus` 从现行 Guide 提取源码，运行 MemoryDocument 与 Rooted 前端入口，保留
独立的旧产物快照和 Counter 诊断见证。调用脚本为 `scripts/check_guide_litmus.sh`。覆盖和限制见
[当前更正账本](guide-conformance.md)，不把诊断门禁视为 native 验收。

## 测试分层

| 层级 | 位置 | 目的 |
|---|---|---|
| 模块单元测试 | `crates/*/src/**` | 私有状态机、验证器和错误边界 |
| 领域 integration test | `crates/*/tests/*.rs` | 公共入口、AST/fact/diagnostic 契约 |
| 变异与压力矩阵 | `parser_*_matrix.rs`、`lexer_*_matrix.rs` | 恢复、复杂度、确定性和栈边界 |
| native/CLI test | codegen/CLI tests | object、link、run、stdout、原子失败 |
| 编辑器 grammar contract | `editors/*/tests` + frontend tests | TextMate/Tree-sitter 与生产词法/语法边界 |

共享表、诊断编号、public fact 与跨 crate 边界由对应领域 suite 共同覆盖；如何按影响面选择和扩大
验证见[开发测试指南](../development/testing.md)。

生成资源门禁的 L0131 变异校准使用 frontend 的 `unit_single_source_analysis` 测试目标。
隔离工作树中分别构建变异和恢复版本，比较同一 I1 源码的诊断码、主 Span 与标签。
该校准只运行 frontend 阶段。生成程序的 LLVM、native 和资源计数仍由 codegen 门禁验证。

## 确定性与失败边界

- 正常用户错误的回归测试重复断言相同 code、Span、detail 和顺序。
- 测试专用 constructor 可以构造不可能的内部产物，用来验证 fail-loud 边界；生产 API 不公开这些
  constructor。

## 本机平台验收

native 夹具按宿主检查 Mach-O AArch64 或 ELF64 x86_64 object 头及平台入口符号。
Linux LLVM IR 插桩测试优先从 `LLVM_SYS_211_PREFIX/bin/clang` 取得 Clang，缺失时回退到
PATH；生产 CLI 链接独立使用 `/usr/bin/cc`。macOS 测试继续使用 `/usr/bin/clang`。

macOS 的 DWARF 调试器测试保留 LLDB 断点/运行断言。Linux 的 DWARF 测试使用匹配的
`llvm-dwarfdump --debug-line` 检查生成 ELF object 中的 `.ko` 文件、行和列，再经系统 C driver
链接并实际运行；该测试不声称 Linux 调试器断点或变量查看已通过。工具前提与未运行平台的
报告规则见[测试指南](../development/testing.md#本机目标与工具前提)。

资源生命周期测试 `ownership_resource_deinit/exchange.rs` 私有域承载root/direct-field replace/swap的十二项完整转移/清理测试；根共享Single/Unit检查入口、原Unit helper与全部断言保持唯一。

`tests/fixtures.rs`保留共享模型/路径/加载校验/重复解析与报告；私有`fixtures/{discovery,execution}.rs`负责发现-sidecar与suite执行，原`tests`模块外置`fixtures/contracts.rs`且FQN不变，平台条件保护原样保留。

Conditional-leaf iteration测试的实例/selector/phi回放器位于私有 `conditional_leaf/replay.rs`；场景、fixture及静态/动态断言留原测试函数，原FQN与三个tail不变，未合并其他独立oracle。

## 用户项目测试

`test --workspace <project.toml> --member <name>` 复用 build/run 的成员选择，将成员 manifest 交给 `test --project`，子进程在该成员目录运行。两种入口均装入依赖闭包的生产根，只有被测项目枚举测试根。按项目归属及根身份标记测试文件。跨项目诊断显示项目名，测试事件从声明所属输入读取根与逻辑路径，保留原限定名和 JSON v1。

`kovenc test` 按 manifest 的测试根给用户源记录 SourceId，仅为测试快照追加 `koven.test`。发现阶段保存整单元基础检查产物和每例的 DeclarationId、名称 Span。所有用例借用同一快照与检查产物，逐例复核声明身份与返回形状。选中入口需要 Display 补全时，对替代产物重新检查，仅供该例发射使用。逐例生成对象、链接与运行，命令结束后不保留检查产物。监督器按进程组处理取消和超时，两条流持续排空，各保留 64 KiB。每例的私有临时目录内另有一个标记路径，经环境变量 `KOVEN_TEST_EXIT_MARKER` 交给子进程；只有 `exitProcess` 的宿主 helper 在 `_exit` 前创建它，监督器据此记 `exited`，不读用户输出、不看退出码（SPEC-0969）。人类报告与 JSON Lines 共用终态计数。[公开合同](../guide/13-program-runtime-standard-library.md#用户项目测试) · [可运行的日志测试项目](../../crates/lang-cli/tests/fixtures/kovenc-test/project.toml)

恰有两个用户输入时沿用原跨文件资源准入。额外测试文件存在时，只从生产源取得恰好两个 SourceId，在完整快照中核对资源声明、唯一调用方和被调方。测试入口编译时把已认证的顶层调用方也纳入 SSA 规划，保证每份证明有唯一消费者；进程只调用选中的测试。额外生产源或不支持的用户 Display 插值仍可导致 deferred ownership。

测试标准源用显式 toString() 实现显示断言，避免向每个测试单元引入待补全的 Display 插值。四个状态断言只借用可空值或 Result，不提取载荷。[日志统计项目](../../crates/lang-cli/tests/fixtures/log-stats/project.toml) 共用生产和测试入口下的内部聚合函数。

开发构建启用 `test-timings` 并显式设置 `KOVENC_TEST_TIMINGS=1` 后，成功命令另向 stderr 输出阶段计数与耗时。用法见[采样说明](../../bench/README.md#测量用户项目测试)。

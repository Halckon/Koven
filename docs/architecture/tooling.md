# CLI、LSP、Formatter 与编辑器 Grammar

> **性质**：当前实现事实 · **状态**：current · **读取时机**：修改 CLI、project、LSP、formatter 或编辑器 grammar 时 · **唯一真源**：对应代码、协议测试和 grammar fixture

## `kovenc` CLI

`lang-cli` 负责 frontend/codegen 编排、诊断输出、链接和进程退出码，不承载语言分析算法。[koven 项目入口与双工具归档](project-driver.md)复用同目录编译器。

当前公开路径包括：

- 单文件 `build` / `run`，接收显式 source、可选 source-root、entry 和输出选择；`check <source.ko> [--source-root <dir>]` 与 `check --project <manifest>` 只跑同一全部 frontend gate（不选入口、不生成 object），退出 0 干净/1 诊断/2 usage 或 operational；`help`/`--help`/`-h` 写 stdout 并退出 0；
- `format` / `format --check`，结果写 stdout，不原地改文件；`doc` 导出 syntax-only 声明 JSON，见 [API 入口](../tutorials/api/README.md)；
- `--message-format=json` 的版本化 JSON Lines 语言诊断，以及 [`kovenc test` 用户项目测试事件](diagnostics-and-tests.md#用户项目测试)；
- 显式 `project.toml` 的本地 project build/run；`source-set --project <project.toml>` 导出 ADR-0021 v1 base JSON。 project build 的裸相对 `.ko` 输出按 cwd 检查 canonical 父目录，与 `./` 拼写一致；source root 内仍拒绝，避免污染后续 discovery。

project loader 校验 version 1 manifest（`[project] language-version` 可选且只接受 `"1"`，缺失时 `check`/`build`/`run --project` 在人类可读格式下于 stderr 提示一行，退出码不变，见 [ADR-0044](../adr/accepted/0044-project-language-version.md)）、root/logical path、symlink/overlap 和 physical file identity，发布稳定只读 source set；导出保留完整文本与逻辑身份，以 canonical file URI 展示，不分析源码。workspace 在同一清单列出成员，检查按成员闭包独立执行，单次 build 从所选项目的用户源码选择入口；专用图通过 `source-set --project <manifest> --graph` 导出。[本地源码模块](../adr/accepted/0046-local-source-modules.md)
std 依次登记 ranges、result、text、display、io、pair。完整标准键碰撞时按相关占用 root 数有界选择首个空闲 `koven-std-N` 供标准源共享，保留用户 root/path 与显示名。宿主按真实 SourceId 分别授权 Result、Display、Pair 或文本原语，Path 复用文本原语。原 SourceMap 移入 `UnitNameSnapshot` 保全源码和名称事实。[SPEC-0831](../archive/specs/0831-path-join.md) · [SPEC-0832](../archive/specs/0832-standard-pair-to.md)
`project_build` 与 single bootstrap 共用 `unit_build`（`check_unit_frontend` 跑全部 frontend gate，`emit_unit_object` 其后选入口并生成 object），借 snapshot/同轮类型环境推进；标准 loader/core 共用中立错误，CLI 不从 cwd/祖先猜 manifest。
共同链在完整 names 前缀后 gate；typed diagnostics 由宿主拦截且先于 entry，再由 `complete_compilation_unit_types`
准入并调用 `analyze_basic_unit_ownership` 共享 basic validation→普通 ownership；宿主验证 raw ownership 后进入单 object、link 与原子 executable 发布。
基础 capability 成功沿基础 ownership/native；常量经 frontend typed/owned gate 后调用 `emit_native_const_owned_unit_object`。
两条已验证路径共用只读 entry shape helper；single 初始 header/逻辑路径错误可在共同链前返回。

单文件先对原源 lex/parse 一次；初始 package header 不完整时在 root IO 前返回完整语法诊断。完整 header 的已声明 package
按用户路径的逻辑目录组件匹配完整后缀，省略 package 时逻辑路径是 source-root 下文件名；显式 `--source-root` 只比较推导根的物理 canonical identity，
不按 symlink 目标重推 package、不新增 symlink 禁令。标准源解析产物与原 ParsedFile 按值交给 `analyze_parsed_unit_names`，
保 SourceMap/SourceId、不复制 AST；不走旧 single 检查链，聚合 lex/parse/name 全前缀后才进入共同 typed/准入/ownership/native。

两宿主保各自 source-set/路径、IO、entry 和呈现：single explicit 只计原用户文件顶层同名 Function，conventional 按该文件 main
的 process shape 筛选；project 按 selector、可见性、body/process shape 过滤。选中后均走共同 Unit owned/native，不另走旧 single lowering。
bodyless single 保 lowering UnsupportedNode，project 保 entry unsupported process shape；frontend 诊断三条路径均 exit1（SPEC-0349 起），operational 错误 single/project 各自 exit2/exit1、
JSON schema 与完整操作错误文本不变。这些 driver 差异不计作类型、ownership 或程序行为不一致。

CLI 以参数数组调用 macOS `/usr/bin/clang` 或 Linux `/usr/bin/cc` 链接 native object，不调用 shell 或重新编译 LLVM IR。
单文件和项目 build 从预留到清理持有私有 staging 目录句柄。清理前仍校验路径身份。macOS build 在私有 staging 收集 dSYM 后依次 no-clobber 发布调试包和 executable；Linux 发布带行表 ELF。链接失败保留结构化错误，目标在 codegen 边界校验。
单文件与项目 `run` 共用私有目录预留逻辑，按 CLI 内核上限重试重名路径，只清理本次创建的目录。链接工具与程序复用进程组取消，回收及私有目录清理后恢复原信号状态。进程内编译仍同步运行，取消在下一外部进程边界阻止启动。子进程结束后分别转发并刷新两个流，转发失败时保留既定退出状态。[SPEC-0864](../archive/specs/0864-run-child-exit-forwarding.md)

实现入口是 `crates/lang-cli/src/main.rs`、`native_command.rs`、`check_command.rs`、`project/`、`project_build.rs` 和
`project_command.rs`；对应覆盖位于 `native_cli`、`project_cli`、`check_cli` 与 `format_cli` integration suites。

## 最终类型消费准入

frontend `final_admission` 共享分类器检查所选source-set的声明/body/initializer及必需类型图，
不只检查entry可达函数，也不扫描整个TypeArena；资格绑定原typed分析，不证明ownership/SSA/native，raw、基础/常量validate及LSP recovery合同不变。
已选call/construction/intrinsic与真实Package/Type身份仅豁免对应静态角色；参数已失败的真实静态callee仅检查selector壳，不消费恢复Deferred。
runtime receiver、实参、function-value callee和返回值仍检查。普通assignment效果检查target/value，不要求结果值。
真实SymbolId/UnitSymbolId把已诊断根因传到引用，保留独立错误；initializer依赖排序不重新推导类型，
健康ForwardValueType和cycle仍拒绝。ordinary `_`有声明身份，只有真实for discard不要求binding类型。
已知Int/String不存在成员沿有界查找用L0080，已证非Result的`?`用L0085；Nothing不新增非法判定。
L0165以私有穷尽映射呈现18项真实Deferred原因，不显示Debug名或扩成功资格；成功描述符缺事实或身份错配仍是内部错误。
未选Member的失败recovery、Deferred或本name精确L0080错误，只在真实静态限定符身份下恢复非值壳；
Member本身的最终类型仍检查，动态receiver及实参不会因该恢复被跳过。
源函数overload的原typed L0123/L0124、Error和无selection证明失败trial，未提交lambda body不作消费root；独立错误仍检查。
直接覆盖在frontend `final_type_admission`（含`iteration_recovery`）与CLI同名测试模块，原能力回归保留原oracle。`complete` 的五项同源final诊断消费者使用MemoryDocument/Rooted双Unit；Single资格身份负控、initializer的L0167差异及独立raw观察仍保留，不将两种布局称为旧/新实现对照。`static_recovery` 的五项 Result/真实错误诊断消费者也使用双 Unit，保留完整 raw/final 诊断及本次 Deferred 根关联；companion 与未解析静态成员的 Single 差异见证继续独立保留。

## LSP

`lang-lsp` 是标准 stdio server，声明 UTF-16 坐标、实时诊断及完整 IDE 语义能力（`definition`、`typeDefinition`、`implementation`、`references`、`documentHighlight`、`hover`、`documentSymbol`、`workspace/symbol`、`completion` 含 `.` 恢复/自动导入/Snippet、`signatureHelp`、`inlayHint`、`prepareRename`/`rename`、`codeAction` 含自动导入/`L0101` 接口实现/未使用导入清理/显式类型标注、`foldingRange`、`semanticTokens/full` 与 `full/delta` 及 `formatting`）。

语言服务器支持单文档及编译单元会话。

- 默认单文档：每个 URI 以原 SourceId 与 `MemoryDocument` 进入共同 Unit names/raw types/ownership，
  URI 只作展示，不充当 root/path；同轮完整诊断与导航交 `UnitAnalysisSnapshot`，无旧 checker fallback；
  raw 错误不伪造执行资格，健康输入仍保真实上游资格，宿主只用既有 builtin 环境；
- `koven.sourceSet` version 1：初始化 payload 提供 immutable base sources，open/change 形成 overlay，每次候选更新重建共同 compilation-unit snapshot，其名称前缀由 frontend `UnitNameSnapshot` 拥有；另提供显式 opt-in `--workspace-manifest`（未提供显式源码输入时从 `workspaceFolders`/`rootUri` 加载 `project.toml`，source-roots 外单文件回退单文档分析；启用增量 `TextDocumentSyncKind::INCREMENTAL`、`textDocument/didSave` 基线刷新及 `workspace/didChangeWatchedFiles` 外部文件/manifest 热重载）与 `--diagnostic-context`（在诊断首行附加出错短源码片段），无参数启动严格保持既有 ADR-0021 FULL sync 行为。

多模块客户端以所选成员执行 `kovenc source-set --project <manifest> --graph`，把 stdout 的 JSON 对象放入 `initializationOptions.koven.sourceGraph`；会话保留每个文件的项目归属和直接依赖，并以打开文档覆盖图中的文本。显式图与 `sourceSet` 互斥。在 `--workspace-manifest` 下，磁盘发现遇到工作区或依赖表时调用同目录 kovenc 导出图；客户端通过 `koven.member` 选择成员，通过清单文件事件重载。失败时显示错误并保留上次成功会话。[配置与重载](../archive/specs/0936-workspace-discovery.md)。`unit_session` 组合唯一名称 owner，后续阶段借其 sources/inputs 与
validated_names；同次 standard_environments 的 type 半边留宿主。names recovery 保留有效导航，
typed diagnostics 先由宿主收集，再调用同一 `analyze_basic_unit_ownership`；成功以
`into_types()` 保存原 typed 而不克隆，NotBasic 取回原 boxed recovery。const（包括仅声明未读）
不进入基础 ownership；raw ownership 即使有诊断或 deferred 仍保留，typed recovery 继续导航。
同轮产物交内部 `UnitAnalysisSnapshot`：先排序完整诊断再建 definition，不增加 CLI 最终类型准入门。
完整 snapshot 与全部诊断 payload 准备成功、逐项发布成功后才替换内存状态；分析、映射或发送
失败保留 last-good。`--workspace-manifest` 的增量同步及单文档模式先提交客户端文本再分析，失败只留下过期快照；过期期间可能依赖过期文件位置的请求返回 `ContentModified`，文本未变的其他源集文件仍可做单文件查询。磁盘重载因分析失败未完成时记为待重载，之后每次文档或文件通知后重试，不需要客户端重发事件；磁盘项目启动时首次分析失败同样如此，期间以过期的空快照占位。未启用该选项的显式源集按 ADR-0021 连同 overlay 保留 last-good。已发消息不能撤回，此边界不是 wire 事务。非空诊断批次按 SourceId 建立
URI 查找索引，主位置和关联位置共享索引。发布仍按配置的 URI 顺序分组，组内保留诊断顺序。
definition 直接消费已保存的 name/type target，不重新解析 package/import 或 overload。

全文格式化读取已打开 snapshot，复用 frontend 固定样式并返回 UTF-16 编辑；语法错误或未打开文档返回 null，不应用结果或改变既有版本合同。
`position_adapter` 使用 SourceMap 的行首与列索引进行 Span 和 UTF-16 的双向映射，含裸 CR 的文档改按 LSP 行尾规则逐行换算（SourceMap 登记源码时记录该标记），拒绝 surrogate pair 中间位置和越界 cursor。`didChange` 的 character 超过行尾时取行尾；行不存在、落在 surrogate pair 中间或起止颠倒时无法应用，文档标记为失步，直到全文替换或重新打开。磁盘发现的源集按解码后的规范路径识别文件，对外沿用客户端的根 URI 与打开时的 URI；显式源集仍只按 URI 匹配。rename 遇到没有目标且 receiver 不是内建类型的同名成员访问时拒绝，签名符合进程入口的顶层 `main` 拒绝改名（形状判定与 native 入口选择共用 `process_entry_callable`）。未收到 shutdown 就 exit 时退出码为 1。
实现入口位于 `crates/lang-lsp/src/analysis.rs`、`open_text.rs`、`source_set.rs`、`unit_session.rs`、`definition.rs` 和
`diagnostic_adapter.rs`；`single_file_oracle` 以已审 Unit JSON 硬比十一原源完整诊断与逐 UTF-8 边界有序导航，旧基线只留历史，坐标变换独立核验。

## Formatter

`lang_frontend::formatting::format_source` 先运行生产 Lexer 和 file Parser；任一语言诊断都会阻止部分
格式化结果。成功路径复用 lexeme slice，规范 horizontal whitespace 和四空格缩进，同时保持 comment、
string segment 与 LF/CRLF 字节。会粘连成另一 token 的相邻对（如 `- -`、`! !`、`? .`）始终保留空格。它不排序声明、不折行、不合并空行。

实现入口是 `crates/lang-frontend/src/formatting.rs`；对应覆盖位于 frontend 的 `formatting` 和 CLI
的 `format_cli` integration suites。

## TextMate

`editors/textmate/syntaxes/koven.tmLanguage.json` 提供 `.ko` 的词法高亮近似；
`editors/textmate/tests/lexical-contract.tsv`、`highlight.ko`、`reserved.ko` 和 `scopes.tsv` 锁定代表性
scope。Node verifier 执行 grammar regex，frontend integration test 用同一数据对照生产 Lexer。
`engine-scopes.json` 与 `tests/corpus/` 还由官方 vscode-textmate/Oniguruma 执行 UTF-16 逐 scope 断言；生产 Lexer 对照相同源码的软关键字身份、插值及恢复诊断。软关键字仅在可识别的声明/控制流形态着色，普通名称保持 identifier；TextMate 仍不承担 Parser 或语义诊断。

## Tree-sitter

`editors/tree-sitter/grammar.js` 是手写 grammar 入口；`src/grammar.json`、`node-types.json` 和
`parser.c` 是锁定 CLI 生成并提交的产物。`src/scanner.c` 集中拒绝硬关键字、未来保留字和解构 `_`。
scanner 通过明确的 external token 与语境 lookahead 识别参数模式、loop、move、to/by；
in/is/as 与 identifier 使用同一整词扫描，避免 input 等名称在运算符位置被拆开；
!in/!is 同时检查字符邻接和整词边界。
命名参数前缀优先于未分组赋值。真实 CLI corpus 与 Python XML 树回归覆盖这些节点、
词区间和非法输入恢复；Tree-sitter 用于编辑器 concrete syntax，生产编译仍只使用 Rust Lexer/Parser。
对应覆盖位于 Tree-sitter 的 Node/corpus tests 与 frontend 的 `tree_sitter_grammar` integration suite。

上述测试的命令与范围选择统一见[开发测试指南](../development/testing.md)。

## CI 工程门禁

当前 workflow 定义 macOS 14 / Ubuntu 24.04 双宿主 check、严格 clippy和组合测试，单次fmt。
组合入口依次执行core（含lang-std）、ownership_iteration、stage、剩余guide_litmus及教程；
保留独立入口，没有skip开关；frontend integration由stage及组合脚本显式列出，组合共23次Cargo调用。
外部Rust编译合同通过当前integration executable的Cargo 1.96 fingerprint选择实际依赖rlib；
同目录旧flags产物可以保留，未知或歧义身份失败，不按时间戳推断。
`editors/**`与教程修改触发Rust路径；内部直接依赖检查为无条件required job。
独立 editor job 对 editor/相关门禁与词法调用规则修改运行锁定的 Tree-sitter 0.26.12，
检查重新生成的产物无漂移并执行完整 corpus 与实际树回归；main/manual 强制运行，
required summary 拒绝该运行时却跳过的结果。
教程源码取自 Markdown 代码块，含 27 个运行示例和 5 个诊断示例。
parameter-report 的四组参数和 argv-word-frequency 的九组参数展开后共有 43 项合同，含 38 项正常运行和 5 项诊断。
跨文件合同只引用fence ID，沿现行project.toml/entry协议运行，定向选择不改变CI默认完整选集。
PR49双宿主实际运行原22项，证据见 [SPEC-0271](../archive/specs/0271-tour-combination-coverage.md)。
后继 [SPEC-0273](../archive/specs/0273-control-body-resource-cleanup.md) 补齐控制体正常出口的资源清理，
原 `gap-scope-branch` 同一源码作为第23项实际合同接线；原始失败证据保留在0271，不改写为当时通过。
PR50 实现提交在两宿主实际执行 23 项，未含线程。[0937](../archive/specs/0937-tour-refresh.md) 已补入原生线程与 channel 示例。
LLVM setup action 统一校验所需工具，CI 汇总策略拒绝必需 job
意外跳过。配置与本地验证不代表远端已运行；实际交付证据见
[SPEC-0239](../archive/specs/0239-linux-ci-gates.md)，使用规则见[测试与分层验收](../development/testing.md)。

## Preview 候选交付工具

`package_preview.py` 以干净 Git 提交为输入，真实构建选定 Rust 1.96.0 的宿主 release CLI，
交叉核对 Cargo artifact 与精确 CLI normal tree，收集项目、目标及构建组件的实际材料。
受控 remap 将构建路径映射为稳定前缀，原始命令/环境证据仅存输出目录；二进制私有前缀扫描失败即拒绝。
包携带教程三文件参数报告及原四组 oracle、外部依赖安装工具、许可材料、manifest 和校验和。
生产成功前复用消费端的合同及完整归档预检，不改变语言语义或 LLVM 链接策略。

`preview_host.py` 核对 macOS 实际 dyld 加载与声明闭包、Linux ELF 解析、canonical 路径、
依赖哈希和工具版本；`check_preview_install.py` 先验全部成员及同源 bootstrap，
复用教程 `run_case` 在独立中文/空格目录执行12条完整 byte 合同，保存宿主失败与清理证据。
Linux 宿主预检增加仅 Ubuntu Noble 的 libxml2 `.9/.10` 有界差hash策略：核已安装包身份与本地
MD5一致性、ELF版本需求/导出和对象大小，来源标为未证；其它依赖与包校验仍严格。
实现head已通过双宿主各12条真实命令及清理/哨兵；真实差hash方向为`.10→.9`，覆盖边界和失败记录见
[SPEC-0322](../archive/specs/0322-preview-libxml2-host-compatibility.md)。
CI 已接线两个生产 job 和两个无 checkout/Cargo 的独立消费 job，按实际 producer artifact ID 传递候选。
PR51实现head的双宿主真实release生产与独立安装各12条命令已通过，精确移除及哨兵核对成功；
原始来源/加载/材料/hash与验收及剩余范围见
[SPEC-0272](../archive/specs/0272-preview-candidate-package.md)，使用方式见[候选包工具](../development/preview-candidate.md)。

## Native sanitizer 检测设施

`native_sanitizer_tests` 将合法 Koven Cell fixture 经现有 frontend/verified SSA/LLVM 管线
生成 IR；私有 Inkwell helper 对全部有定义函数添加 ASan 属性，并分别在实际字段读取、
分配初始化和 Cell drop glue 注入地址错误。对应 Clang 后置 IR 必须在指定函数出现检查；
去掉属性但保留 ASan flags 的对照必须无该检查。原有 allocator counter 独立验证一个 owner
恰好释放一次，避免它的全局 live pointer 干扰泄漏检查。

`scripts/check_native_sanitizers.py` 的 Linux x86_64 入口运行 ASan 正反与关闭对照，
另以 `-fsanitize=leak` 验证正常/删除 free/关闭检测；固定 LLVM21.1.8 和 compiler-rt。
LSan两组通过测试专用C入口和Linux linker `--wrap=main` 在worker执行原Koven main，
精确匹配fixture无参数main ABI，join后返回原退出码，让包含Cell指针的线程栈先退出根集合；原LLVM不改，
默认stack/register/TLS扫描保留。线程创建/join失败直接成为普通执行错误，不触发退出时泄漏检测。
Linux driver 对导出 Cargo 整体限时，并对 sanitizer 命令逐项限时；超时终止对应子进程组。
普通 codegen suite 的 counter 调用没有独立期限。Linux test job 将源文件、IR、精确命令、版本和结果保留到 CI artifact。
Linux 必需步骤覆盖 [13 个程序的双入口](../archive/specs/0567-v1-release-evidence.md#主干-c073a0695-联合核验)，失败传递到 required summary。[导出端](../archive/specs/0925-v1-program-sanitizers.md)复用生产进程入口规划并按程序授权标准源。发布核验按程序名选择 Unit 或 Result 合同，与探针共用三份 IR 的入口核对，Result 另验标签、错误输出和退出状态。
本机已验证资源计数、三层 IR 检查与属性关闭红测；Linux CI实际通过8组ASan与4组LSan动态对照。
LSan曾因残留主线程栈指针视为可达而漏报；worker入口已验证故意泄漏报告4字节/1对象，
正常与关闭检测对照无报告。macOS仅有普通IR/counter测试证据，动态ASan/LSan未验收。
UBSan 对 Koven IR 未覆盖；不声明栈 lifetime、容器逻辑长度、并发或完整内存安全证明。


## 有界资源生成检查点

`scripts/generated_owners.py` 以固定seed、结构化操作生成8有效/8非法程序，独立owner模型
计算输出与计数，renderer记录UTF-8诊断occurrence。`native_generated_owner_tests`只导出真实
frontend/SSA/LLVM与计数产物；独立frontend-only入口不读取分配预期，也不进入LLVM。
`check_generated_owners.py`逐case精确调用测试二进制，校验stdout/计数/诊断及Linux动态检测。
Linux要求LLVM21.1.8；macOS沿用支持的21.1.*。workspace-local prefix的实际版本及runtime
archive核验不依赖系统安装数据库，包来源查询结果单列记录。

进程预算、原始输入/环境/哈希、首个失败与缩小记录分离；缩小和重放共享绝对deadline，
最后一次重放越界、I/O失败及候选原因变化不能误报成功。LSan runtime fatal单独归工具失败。
现有双宿主 Targeted Tests 串联固定 16 案例、G3 校准、G4 checker 红绿恢复与 G5 缩减，always 上传证据。
实现 head `2fcd6c54` 的 PR CI 37306570508 实际 15 个 job 全部成功；两宿主 G4/G5 完整通过。
Linux 必须完整检出 ASan/LSan，校准与 acceptance 为 pass；Mac 在当前项目工具链/runtime 切片中
仅允许 `address:macos-asan-unsupported` / `leak:macos-counter-only`，如实记录 partial 与 requirements_met=false。
这是当前宿主分工，不泛化为 macOS ASan 的普遍限制；G4/G5 缺失或工具故障仍失败。

G4 保存真实 checker patch、红绿各自 command/stdout/stderr/result 以及源码恢复 hash/diff。
G5 对固定 Holder 析构见证 `drop:holder` 注入缺失 deinit 的真实 LLVM 故障，逐候选先验证同输入
clean 正常，再验证 fault 同因失败；目标不唯一或消失直接失败。最新两宿主各 13 对实际产物
复核仅删除目标调用，9→5 操作、717→551 字节，三次确认；局部最小只相对于当前有界结构变换集。
预算为 32 候选/120 秒；incomplete、flaky、工具/I/O 故障保留最佳候选与报告，不误报最小。
该设施验证受控资源故障的缩减能力，不代表发现生产编译器缺陷；G3/G4 不能替代 G5。
当前实现身份、原始报告、制品 hash 与验证局限见
[有界资源生成交付证据](https://github.com/Halckon/Koven/blob/8c6907c238cc0e040bed4541203e450a5f53552b/docs/development/evidence/generated-owners-0269-delivery.json)。

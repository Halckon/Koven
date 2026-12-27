# 流水线与 Workspace

> **性质**：当前实现事实 · **状态**：current · **读取时机**：修改 crate 边界、编译阶段或构建编排时 · **唯一真源**：`Cargo.toml`、代码与测试

## Workspace 边界

根 workspace 固定包含八个 member，依赖保持单向且无环：

| Crate | 当前职责 | 直接 workspace 依赖 |
|---|---|---|
| `lang-frontend` | Source/Span、Lexer、Parser/AST、名称、类型、所有权、纯分析 snapshot、诊断、formatter | `lang-frontend-kernel` |
| `lang-frontend-kernel` | 零依赖的所有权纯判定内核（[ADR-0048](../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md)）；`lang-frontend` 仅在影子对照中调用，不参与生产判定 | 无 |
| `lang-codegen` | typed SSA、验证、frontend lowering、LLVM、object 生成 | `lang-frontend`、`lang-codegen-kernel`、`inkwell` |
| `lang-codegen-kernel` | 零 LLVM 依赖的 Codegen 纯算法内核，供 F6 证明共用 | 无 |
| `lang-cli` | `kovenc` 命令、诊断渲染、project discovery、链接与运行 | `lang-frontend`、`lang-codegen`、`lang-cli-kernel` |
| `lang-cli-kernel` | 零第三方/零 LLVM 依赖的 CLI 纯算法内核，供 CLI 与 F6 证明共用 | 无 |
| `lang-lsp` | stdio LSP、单文档和 source-set 会话、诊断与 definition adapter | `lang-frontend` |
| `lang-std` | Cargo 边界及 `koven/prelude.ko` | 无 |

共享 edition、MSRV、发布属性、lint 和依赖版本在根 `Cargo.toml` 集中维护；实际版本只以该文件和
`Cargo.lock` 为准。LLVM 只出现在 `lang-codegen` 内，frontend 类型和 AST 不暴露 LLVM 表示。

`scripts/check_workspace_dependencies.py`从`cargo metadata --locked --offline --no-deps`核对
八成员和七条允许内部直接声明边；normal/dev/build、target、optional和rename声明都参与检查。
非成员path、重复边和反向边被拒绝。它不声称验证transitive graph、patch、Cargo配置或lock freshness。

## 编译数据流

```text
SourceMap
  → LexedFile
  → ParsedFile / SyntaxAst
  → CompilationUnitIndex / CompilationUnitNames
  → CompilationUnitTypes
  → CompilationUnitOwnership
  → OwnedCompilationUnitView / ConstOwnedCompilationUnitView（独立能力）
  → unit plan / typed SSA Program
  → verified LLVM module
  → object
  → linked executable
```

单文件和 project CLI、LSP 单文档与 source-set 使用 compilation-unit 产物；仍有真实消费者的
`TypedFile` / `OwnershipCheckedFile` 底层入口暂未退役，Unit 共享的 `resolve_names` /
`NameResolution` 算法保留。每一阶段显式接收前一阶段结果和共享身份，不通过全局可变状态交换事实。

可执行后端只消费 validated compilation-unit gate。普通源码错误留在 recovery 产物中；来源、分析
环境或阶段身份不匹配属于内部错误，不会伪造成语言诊断。

## 共享 unit 名称前缀

`analysis::analyze_unit_names` 移动宿主提供的原 SourceMap、显式 UnitSourceDescriptor 列表
及 NameEnvironment，按调用方顺序完整 lex/parse，再复用 index→names。它不做 IO 或后续
类型检查，也不提前拒绝普通源码诊断；foreign SourceId 的 Lexer(Source) 错误先于 index
才发现的非法 path，到达 index 后保持原输入校验与诊断排序。

`UnitNameSnapshot` 按值拥有原 map、canonical 配对的 descriptor/ParsedFile Vec、环境及
names.validate() 的原 Result（validated 或 boxed recovery），没有自引用或 AST clone。
字段封闭，只读 getter 与 inputs() 的临时借用投影保留 SourceId/Span 身份；调用方拥有
inputs Vec，使其 slice 的生命周期覆盖 0249 view。map 中未显式列出的源码不进入 unit。

CLI project 完成 discovery/path 校验后调用此前缀；单文件 bootstrap 将原用户 ParsedFile 与
受信标准源交给 `analyze_parsed_unit_names`，二者共用 unit_build。names及typed诊断 gate 后先通过
[最终类型消费准入](tooling.md#最终类型消费准入)，再进入basic/const及ownership/entry/native。
LSP 单文档直接用 MemoryDocument→Unit names/raw recovery→共同 snapshot，无旧 checker fallback；
source-set 仍保留 validated_names gate、typed recovery、NotBasic 无 owned 及 prepare/publish/commit。
原 202 行 `analyze_single_file` 门面和导出已删除，不保旧内部 API 兼容层。generated-owner exporter
及 boxed-enum LLVM helper 消费同次 Unit 产品，严格 final 准入先于真实 basic/const ownership；
资源/故障/校准验收仍在原 CI 合同，不以普通 native 正控替代。对应合同为 `unit_single_source_analysis`、
`single_file_fact_compile_contracts`、Unit 私有 recovery 测试和既有 Unit capability/lifetime contracts。

## Rust 调用方：从 Single 迁移到 Unit

普通编译或生成对象的调用方可按下列顺序迁移。旧 Single 的名称、raw 类型和所有权入口暂留；
单文件最终资格函数及其返回类型已退出生产公开面。迁移不承诺旧诊断顺序、恢复产物或阶段身份错误与 Unit 完全相同。

1. **名称**：公开的单文件名称阶段已退役，使用
   [`index_compilation_unit`](../../crates/lang-frontend/src/name_resolution/compilation_unit/index.rs) →
   [`resolve_compilation_unit_names`](../../crates/lang-frontend/src/name_resolution/compilation_unit/names.rs)，并检查名称诊断及
   `names.validate()`。宿主持有原 SourceMap、明确列出的源码以及与 SourceId 配对的原 ParsedFile。
   真正的内存文档用 `SourceUnitInput::memory_document`；有根路径的输入用
   `SourceUnitInput::new` 并保留根身份与逻辑路径，不从 package 猜路径或隐式发现其他文件。
   也可用 [`analyze_unit_names` 或 `analyze_parsed_unit_names`](../../crates/lang-frontend/src/analysis/unit_names.rs)
   取得拥有这些输入的 `UnitNameSnapshot`，并在使用借用视图时保留投影出的 inputs。
   剩余原 Single 类型／所有权测试从已验证 Unit 名称产物读取同源局部符号身份，保留原清理断言。
2. **类型**：用 [`check_compilation_unit_types`](../../crates/lang-frontend/src/type_checking/compilation_unit/bodies/checker.rs)
   取代 `check_types` 并检查诊断；再对同一产物执行
   [`complete_compilation_unit_types`](../../crates/lang-frontend/src/type_checking/final_admission.rs)。原始类型结果无诊断，或随后能通过 Basic 验证，都不等于完成最终类型准入。
   原 `complete_file_types` / `FinalTypedFile` 仅供 crate 内历史回归；Map 六个动态实例原样断言仍由 core 测试执行，
   原 integration 目标继续验证同一组源码的两种 Unit 布局。
   普通源码诊断与身份不匹配等内部错误分别处理；不要用重新解析相同文本替代这一步。
3. **所有权**：替换 `check_ownership` 时，Basic 路径先做 `typed.validate()`，再调用
   [`check_compilation_unit_ownership`](../../crates/lang-frontend/src/ownership_checking/compilation_unit/analysis.rs)；
   [`analyze_basic_unit_ownership`](../../crates/lang-frontend/src/analysis/unit_basic_ownership.rs)
   只合并这两步，不做最终类型准入、诊断处理或常量回退。
   `BasicOwnershipOutcome::into_result()` 的 `NotBasic` 分支仅表示未获得 Basic 能力，并返回原类型产物；需要常量支持时，对该产物显式做 `validate_constants()`，再调用
   [`check_compilation_unit_constant_ownership`](../../crates/lang-frontend/src/ownership_checking/compilation_unit/constant.rs)。
   两路都须检查所有权诊断并验证 ownership 产物，再用同一组来源、名称、类型环境和分析产物建立对应的
   [普通](#普通-owned-unit-交接)或[常量](#常量-owned-unit-交接)视图，交给后端。

完整顺序见 CLI 内部的 [`check_unit_frontend`](../../crates/lang-cli/src/unit_build.rs)；目前没有把上述
严格流程封装成单个公开 API。[Unit recovery](../../crates/lang-frontend/src/analysis/unit_recovery.rs)
用于继续收集诊断，不能替代严格准入或提供可执行后端输入。

旧 Single 测试中的顶层普通 `val first = 1` 可以到达所有权阶段；同样源码在 Unit 的最终类型准入阶段
会以 `L0167` 拒绝。迁移这类运行时值时，应在入口或函数内构造，再显式传递；若值本来就是编译期常量，
可改为 `const val` 并走常量能力分支。不要用跳过最终准入的方式保留旧行为。

## 普通 owned-unit 交接

frontend `ownership_checking::owned_compilation_unit_view` 接收 sources、inputs、validated names、
environment、validated types/ownership，返回 `OwnedCompilationUnitView<'view, 'parsed: 'view>`。
六字段私有且不可变；五个 getter 只读 sources/inputs/names/types/ownership，环境只保留借用。
调用方拥有 SourceMap、ParsedFile 和阶段产物，临时 inputs 与 view 在调用栈建立，不复制 AST、
不存回自引用 snapshot。const 和 recovery 类型不能进入 factory，也没有 unchecked 或 mutable 入口。

工厂一次重建 index，依次核 source/input、names index、signatures 保存的 index/names owners/
type environment 快照、owned 对应的 typed body owner，随后丢弃 rebuilt；下游读取 names 既有 index。
签名 `is_compatible_with_index` 是 frontend crate-private 共享比较；旧 public compatibility 仍自行
建 index。合法 clone、输入重排及同 T0 重做 ownership 保持有效，fresh T1 与 O0 仍拒绝。
basic 与 const 工厂共用私有 source/name/signature 来源门；输入非法仍优先返回
`MismatchedSource`，合法输入的分析身份不匹配返回 `MismatchedAnalysis`。两工厂分别核对
各自的 ownership→typed owner，公共签名与能力隔离不变。

ordinary native 从 view 直接到 view lower、私有 raw-facts driver 和 planner，不回旧校验入口。
旧 native 保持八参签名，先调用用户 `entry.into()` 恰一次，再 factory 并转新入口；旧 lower/
planner 保留受限可见性并各自通过 factory。CLI project ordinary 分支在原 entry selection 后建 view，
const fallback、诊断分流、独立 const capability/gate 和共享 raw-facts driver 保持原边界。

普通 unit 发布顺序保持 factory→entry shape→lower/SSA verify→native entry plan→reserve→
LLVM/layout/object emission→atomic commit；旧 native 的用户 Into 在 factory 前完成。
身份、entry、SSA 与 entry plan 失败不 reserve；LLVM/layout 检查仍在 sibling 上执行。
[SPEC-1424](../archive/specs/1424-v1-survey-repairs.md) 在原始模块验证后、对象发射前，
只将全部入边是同一上游 PHI 的整数或结构体 PHI 替换为该值，跳过自引用和指针，并再次验证模块。
调试 IR 文本仍显示折叠前的完整入边。LLVM 将已验证模块发射为对象缓冲区，文件写入使用原 OS 路径，并将 I/O 错误返回给 sibling
发布事务。普通/const、legacy/view 共用这条边界。现有 test-only TLS 路径注入覆盖真实
ENOTDIR、目标存在/不存在、旧目标保留和 sibling 清理；移除注入后再走正常 object/link/run。
Linux 另覆盖非 UTF-8 父目录与打开后写入 ENOSPC。H1/H2 覆盖 CLI 邻层保护。

`ssa::unit_source_query`集中按canonical index和SourceId first-match查询原ParsedFile借用；
unit driver一次构建vector，同时借给planner和lower。standalone planner仍独立构建查询，
两driver的能力边界保持。

[原合同基线](../archive/development/unit-handoff-contract-baseline.md)的八项身份已保留并扩双路，另加 Into 顺序测试；
实际通过范围、Display 逐字 oracle、reserve 与生命周期证据见[0249 账本](../archive/specs/0249-owned-unit-borrowed-handoff.md#6-唯一验收账本)。
[动态计数与同期采样](../archive/development/owned-unit-handoff-measurement.md)分别验收；次数减少已实测，耗时噪声不支持性能收益结论。

## 常量 owned-unit 交接

`const_owned_compilation_unit_view`单独绑定sources/inputs/names/environment与const typed/owned
六项借用。一次index后复用同一indexed签名身份比较，再核const owned对应的typed owner。
`ConstOwnedCompilationUnitView`字段私有，只读facts与原`ConstEnabledOwnedUnit`一并保留；
materialization和short-circuit不丢失，没有basic/const转换。零常量的专用ownership仍独立。
旧`emit_native_constant_unit_object`与私有const lower各经一次工厂转接；新
`emit_native_const_owned_unit_object`及私有view lower不再重建index。CLI project const分支
在原entry选择之后创建view，错误仍走codegen映射；LSP source-set 的 NotBasic 无 owned，单文档保留 raw ownership。
普通路径上述发布顺序、错误类型及原子提交合同同样适用；完整能力、双路身份和动态计数
的实际验收见[本片账本](../archive/specs/0254-const-owned-unit-borrowed-handoff.md)。

## 目标与产物

当前 native 路径按编译器宿主选择目标，不提供 `--target` 或交叉编译：

| 宿主 | LLVM target | 目标文件 | CLI 链接 driver |
|---|---|---|---|
| AArch64 macOS | `aarch64-apple-darwin` | Mach-O 64-bit AArch64 | `/usr/bin/clang` |
| x86_64 Linux + glibc | `x86_64-unknown-linux-gnu` | ELF64 x86_64 | `/usr/bin/cc` |

LLVM 21.1.x / Inkwell 0.11.0 启用 AArch64 与 X86 backend feature。LLVM adapter 的
`native_target_triple` 验证宿主架构、系统、GNU 环境与 64 位指针组合，由同一 TargetMachine
设置 triple、DataLayout 和生成 object；不支持的宿主返回 `LlvmAdapterError::Target`。
两个目标均使用 generic CPU、无额外 CPU feature、PIC 与默认 code model。系统 C driver
负责平台启动对象与系统库。
object 和 executable 使用同目录临时文件并在成功后原子发布；失败不覆盖旧目标。
支持范围的长期决定见 [ADR-0026](../adr/accepted/0026-linux-x86-64-native-host.md)。

标准库公共源码位于 `crates/lang-std/koven/`。当前单文件和 project CLI 均通过
[`standard_sources.rs`](../../crates/lang-cli/src/standard_sources.rs)显式追加
`koven/algorithms/ranges.ko`（授权范围原语）与 `koven/core/result.ko`（按 SourceId 授权为内建
`Result`/`Ok`/`Err`，SPEC-0349）。`prelude.ko` 中的 `Pair` 与 bootstrap 入口不自动注入普通 CLI。
frontend 只消费宿主明确提供的输入，不隐式读取文件系统。

## 不变量

- `SourceId`、AST ID、symbol ID、type ID 和 SSA entity ID 都只在各自 owner 内有效。
- 稳定输出按逻辑身份排序，不依赖 source 加载顺序或随机哈希迭代。
- frontend 只发布语义事实；codegen 不重新执行名称选择或类型推断。
- CLI/LSP 负责 IO 和协议适配；库层不直接打印用户诊断。

### 条件资源接收者和 Result 错误退出

普通 Unit 路径按 [SPEC-0933](../archive/specs/0933-conditional-resource-result-propagation.md) 校验条件分支的消费式接收者。Unit 认证精确调用、根绑定和 Move 事实；Refine 将同一错误载体的返回与其普通清理事实绑定，同时保留正常合流处的 owner carrier。此处不定义 Socket runtime 或新的进程入口合同。

[SPEC-0943](../archive/specs/0943-conditional-resource-observation.md) 将获取、借用观察和条件消费绑定到同一资源根。观察失败时调用方仍负责清理，消费失败时已交付资源；两条错误边不能共用无条件析构。静态获取支持已验证的纯 Copyable 嵌套请求；项目入口以宿主追加时记录的 SourceId 区分标准资源与用户双源，校验实际消费成员，不按包名授权。

### 普通类字段返回和插值

[SPEC-0934](../archive/specs/0934-ordinary-class-return-and-string-interpolation.md) 复用普通 Unit 的字段投影和清理事实。标量字段在两条路都可达的 `if` 分支内提前返回、且精确匹配原 owner 的已发布清理时才触发 Refine；直接 String 字段在插值片段追加完成之后结束临时投影借用，不结束来自调用方的父借用。

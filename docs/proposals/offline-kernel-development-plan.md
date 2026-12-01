# 离线所有权内核开发计划

> **性质**：非规范离线工程候选 · **状态**：未启用 · **读取时机**：组织独立的所有权、借用和析构验证时 · **唯一真源**：本页维护离线开发的模块边界、基线迁移和验收顺序

本计划以 [Guide v0.47](../guide/README.md)、[IR0 候选](ir0-ownership-graph-draft.md) 和 [J30](evolution-08-compiler-ir-escape-simd-selfhost.md#24-决断) 为约束。当前工作属于 Phase A。固定对照来自 [#518](https://github.com/Halckon/Koven/pull/518)，条件析构的图级结果与原生缺口记录在 [#519](https://github.com/Halckon/Koven/pull/519)。首期使用合入点 `7c90d95cd58c89404e4cf23fe7753bf3974709dd` 上已经可以重放的十例差分。条件析构另保留其工具错误，原有分母始终为十例。

## 模块与 crate 边界

把内核做成可独立调用的确定性分析。给定中立输入和规则档位，返回结构错误、语义拒绝或通过的图。文件、进程、JSON、日志与报告归适配层。局部槽、资源、loan 和源码地点用显式身份关联，分析状态由一次函数检查拥有。

| 模块 | 职责 | 依赖 |
|---|---|---|
| 基线与语料 | 按 Git 提交保留演算、图、语料和预期。记录对照编译器的来源与实测结果。 | Git 历史与已保存的二进制。 |
| 中立输入与构图 | 交付函数、解析后的局部与调用身份、类型能力、Place 和 Span。把 CFG 与引用合法性集中核对后交付结构通过的图。 | 中立输入合同。 |
| 所有权分析 | 管理初始化、Move/Transfer 和 loan 活性，按可达路径判定冲突。通过的产物保存析构所需的已验证事实。 | 结构通过的图、已声明的类型能力。 |
| 资源义务与析构校验 | 从通过所有权分析的图独立追踪资源身份和出口义务，另核对候选清理条件、次数与顺序。 | 已检查的资源与控制流事实。 |
| 差分执行与诊断 | 调用固定 `kovenc`、参考演算及独立图，保留原始分类，比较预期、诊断位置和可用证据。 | 基线与上述模块的公开产物。 |

**首期保持现有 Python 包。** `ir0_graph`、`ir1_ownership`、`ir1_cleanup` 和差分执行器已经有可复用入口。首个 Rust 试验若通过下一阶段复审，使用 `scripts/loan_kernel/rust/` 下的一个私有 package 和自己的 `[workspace]`，通过两个 `cargo metadata --no-deps` 结果核对 workspace 隔离。用 `input`、`graph`、`ownership`、`cleanup` 模块划分职责，依赖限标准库。私有构造确保只有结构合法的图进入所有权分析。宿主和命令行代码留在适配层。Python 当前的 `analyze` 返回判定，清理核对器会重新调用它；Rust 的借用与清理并行前需先冻结通过图的产物、可支持的清理范围、诊断和执行次序证据。初始化、loan、来源共享同一 CFG，按证据决定是否需要共享遍历。

后续拆 crate 的条件是出现第二个真实消费者、依赖与编译成本需要隔离，或需要独立发布的稳定数据合同。每一次拆分都要验证依赖方向和接口收益。J30 后由正式架构决策确定生产 crate 放置与 workspace 成员。

## 基线及迁移协议

**用完整 Git commit 固定基线。** 从 `7c90d95cd58c89404e4cf23fe7753bf3974709dd` 建一个干净的 detached worktree，得到同一份原型、语料、预期和相对路径。tag 可以作为查找用的别名，证据记录写其解引用后的完整提交 SHA。重放命令和档位沿用 [#518 基线](https://github.com/Halckon/Koven/pull/518) 已验口径。

对照编译器单独记录源码 commit、二进制 SHA-256 和必要的宿主/工具链。现有差分报告会记录哈希；比较其他已核实的编译器时，用可选 `--compiler-revision <完整 SHA>` 填入来源提交。参考演算修订和报告格式保持独立。编译器构建来源由构建记录核实。P0 首轮的两份 macOS arm64 工件及各自的 `build.json` 保存在主 checkout 的 Git 忽略目录 `.local-artifacts/offline-kernel/sha256/<sha256>/`，重放依赖对应 LLVM 运行环境。

v1 推进时，先在同一套图、语料和预期上重放旧、新两份编译器，记录接受、拒绝、诊断位置或工具失败的变化。随后把需要更新的语料和预期另提交，保留旧 SHA 供历史重放。两次构建间若没有编译器源码和依赖变化，结果用于验证对照工件轮换；编译器行为变化后的兼容性另验。

### 用 v1 的类型事实重放字段切片

完整重放基线为 `78e557317bcae66b1f0161db97cd77f4be676d39`。检出该提交，在仓库根目录运行 `cargo test --locked --offline --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml`。独立[测试宿主](../../scripts/loan_kernel/phase2_replay/tests/fields.rs)从单文件源码建立通过名称与类型检查的快照，读取指定顶层函数里的直线调用。宿主根据变量绑定确认是同一 Own 根，用实例化字段和所选形参的身份、类型能力及原始字节区间构造输入，再调用 `field_values::check`。超出覆盖范围的语句或有诊断的输入使该次重放失败。内核和生产前端分别位于该宿主的本地测试依赖中；根 workspace 保持五个成员，离线内核仍只需标准库。

首次取证使用主干 `52d69cccdedefe475bf47aee52cb3648d342b91f` 的前端。四份既有源码都通过 Phase 2。内核得到两例接受、两例拒绝，两份 P0 固定编译器的静态诊断与下文字段表一致。将 `first` 改名为 `payload`，再在读取前加入中文注释后，L0132 主区间随源码变为 `192..199`，字段声明和形参变为 `45..52`、`81..99`。交换泛型类型实参，使同一字段实例化为 Int 时，内核和两个编译器都接受。

此重放覆盖一个已初始化的 MoveOnly 根、一级普通字段和单个 Own 实参。它验证正常调用路径上的复制与交付。原生析构时机、跨 Unit 和生产阶段交接继续按各自的验收记录推进。轮换 v1 时先用 Git 核对两次检出中的宿主、内核和四份语料是否相同，再运行同一命令。记录有变化的输入，保留 P0 的编译器差分作为独立对照。专用原型 CI 随离线切片变更运行。仅前端源码或 manifest 变更时，由 v1 基线轮换在目标提交重放，或使用专用工作流的手动入口。

## 依赖与实施顺序

```mermaid
flowchart TD
    A[固定 #518 语料与 Guide 档位] --> B[Git 提交与编译器身份]
    A --> C[现有差分执行器记录来源提交]
    B --> D[同语料的历史与候选 v1 双基线重放]
    C --> D
    D --> E[独立 Rust 试验的中立输入]
    E --> F[结构校验和整值 Move/Transfer]
    F --> G[同步 loan 与来源]
    F --> H[整值清理义务]
    G --> I[组合对照、故障注入与测量]
    H --> I
    I --> J[提交 A09 候选证据]
    J30[J30 与新 ADR] --> K[首个生产迁移切片]
    J --> K
```

| 优先级 | 阶段 | 验收和并行边界 |
|---|---|---|
| P0 | 建立可迁移基线 | 独立复审后并行核对固定提交、编译器和差分入口。旧调用保持兼容。历史基线判定 10/10、诊断 5/5，同语料另实测一个较新构建。 |
| P1 | 独立 Rust 试验 | 先冻结中立输入和能力来源，交付最小手写图的直线转移、分支及移动后使用。模块围绕单一图所有权接口实现，`.ko` 语法或已判定的旧所有权事实不作为输入。Rust 与 Python 对齐同一可观察判定，坏图和用户拒绝各有反例。 |
| P1 | 借用与清理 | 通过整值分析后可并行验证同步 Shared/Inout 与无环清理。共享必要的阶段产物。单一资源随转移跨边保留身份，合流条件析构的原生错误保持已登记，并在条件满足时重放。 |
| P2 | 扩展及测量 | 按支持范围加入包装来源、循环资源身份和部分移出。用分支扇出及回边用例测状态和开销，保留最小反例。完成独立对照后更新 A09，生产路径按 J30 单独推进。 |

P0 分工分别核对 Git 基线、差分入口和真实二进制重放。P1 先冻结输入与通过后的图产物，再并行实现图校验、所有权分析和宿主侧对照测试。生产 E2/E3/E5、parser、真实 Unit、Refine/SSA 和根 `Cargo.toml` 按现行合同推进。

## 独立复审结论

P0 复审确认历史重放须固定独立图源码，轮换时报告须记录实际编译器身份，严格重放须保留二进制工件。本轮用 Git commit 固定源码，用构建记录关联工件。Rust 试验开工前另审成功图产物、清理语义和 workspace 隔离。生产准入随 J30 独立评审。

## P0 首轮验证

在 #518 合入提交的干净目录运行 `python3 -m scripts.loan_kernel.kernel_differential --compiler <固定 kovenc>` 可重放历史对照。候选对照在含新参数的开发检出中运行，传入对应二进制，并增加 `--compiler-revision 7c90d95cd58c89404e4cf23fe7753bf3974709dd`。运行前用 Git 核对参与对照的图、演算、语料和用例预期仍对应锚点。本轮候选使用基于 `7c90d95c` 的本地检出，差分入口增加了编译器来源参数。

| 对照 | 编译器来源修订与二进制 SHA-256 | 实测结果 |
|---|---|---|
| 历史 | `5d9796386b09a5a513270e3e1a468f542920c33d` / `4b90709355ec458a0170c1c067f02a3bad9cbd3e10136fabc13c0755707dbe52` | 判定 10/10，拒绝诊断 5/5。 |
| 候选 | `7c90d95cd58c89404e4cf23fe7753bf3974709dd` / `f277132aa201610435454bc37f9ee503b17549309c576a5f62e6697dacf0059f` | 判定 10/10，拒绝诊断 5/5，报告记录候选修订。 |

两次构建的 `crates/`、`Cargo.toml` 和 `Cargo.lock` 相同，实测覆盖了工件身份迁移。不同编译器源码的对照见下一节。条件析构主例的原生 `deferred codegen facts` 继续保留，属于另一个验收范围。 [条件析构记录](https://github.com/Halckon/Koven/pull/519)

### 编译器源码变化后的重放

保留 #518 的十例、参考模型和图源码，用 `bdd9c69cafda659ea5b5f00ededc283bc9b7c937` 的差分入口传入实际的 `--compiler-revision`。从下表两个 Git 提交独立取出干净源码，在 macOS arm64 上用 Rust 1.96.0、LLVM 21.1.8、`CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 cargo build --locked --offline -p lang-cli --bin kovenc` 重建。两个提交的 `crates/` 内容不同。每次重放的对应输入摘要一致。本轮的本地构建记录以 `build-<源码提交>.json` 命名；#526 合入点复用了首轮历史工件的二进制哈希。

| 编译器源码提交 | 实际二进制 SHA-256 | #518 判定 / 拒例诊断 | caller 分支 / 一级字段重借 |
|---|---|---|---|
| `bff0be0eef54f5d18b2581f1d2ee5301ee609570`（较早主干） | `f581b8de85ea2625a665600a150e4b1ab44623ffb6b26b58dde0a1cdd9277b72` | 10/10、5/5 | 4/4、4/4 |
| `387614cdd27b201846d351a65388621b8ff8ee3f`（#526 合入点） | `4b90709355ec458a0170c1c067f02a3bad9cbd3e10136fabc13c0755707dbe52` | 10/10、5/5 | 4/4、4/4 |

扩展各有一例接受、三例拒绝。caller 在 `0234e3636a628f3e5fae3b174c1587608307eff3` 运行 `ir1_caller_branches --rust-replay`，字段重借在 `169f1dd7eb508dc395c893b0435cfa40b3aa4053` 运行 `ir1_projected_reborrow`。命令以 `python3 -m scripts.loan_kernel.<模块>` 启动并传入 `--compiler <工件路径>`。两个固定工件对条件析构主例的 `check` 和 `run` 均退出 2，原因为 `ownership analysis contains deferred codegen facts`。该项单独记录。[caller 重放源码](https://github.com/Halckon/Koven/tree/0234e3636a628f3e5fae3b174c1587608307eff3/scripts/loan_kernel) · [字段重借源码](https://github.com/Halckon/Koven/tree/169f1dd7eb508dc395c893b0435cfa40b3aa4053/scripts/loan_kernel)

在后续主干提交 `728508a6a9945587526865b741e373752c982a1c`（#577 合入点）用相同工具链从干净的 Git 源码重建，工件 SHA-256 为 `803356246d42363db98b0af1b71a21a91a41cbce0fa1b5064befc034ca8f1a15`。同一差分入口对 #518 原十例均完成三方比较，五例接受、五例拒绝，五项拒例诊断均匹配。#519 原始条件析构的 `check` 与 `run` 均退出 2，stdout 为空，仍报 `ownership analysis contains deferred codegen facts`。本轮继续用完整源码提交和实际二进制哈希登记基线。

另按[双文件项目重放步骤](https://github.com/Halckon/Koven/blob/f9132e200bf3a8888840d3da6c6618448204bebc/docs/proposals/offline-kernel-development-plan.md#跨文件返回借用的原生观察)将 `Observe.ko` 追加到临时项目的 `src/app/Wrap.ko`，并在另一份副本将 `nameOf` 的条件返回体替换成 `= leaf(second, source)`。两个包装函数版本均通过项目检查。条件返回版运行两个入口均退出 1，stdout 为空，报告 `frontend lowering failed with UnsupportedNode`。表达式体版的两个入口均退出 0，依次输出三行 `taken / first / taken` 和 `taken / second / taken`。

### 在同一宿主上轮换 v1 前端

运行 `scripts/loan_kernel/replay_phase2_baseline.sh <宿主修订> <v1前端修订>`。两个参数接受本地 Git 可解析的提交或 tag，命令打印各自的完整提交 SHA。第一次选择已验证的宿主，之后只改第二个参数即可比较前端版本。

```sh
scripts/loan_kernel/replay_phase2_baseline.sh 9249982455295acf00637b71cd2946fe56c008ac bff0be0eef54f5d18b2581f1d2ee5301ee609570
```

宿主提交提供整个 `scripts/loan_kernel/`（含独立 Cargo 锁文件）及树外的 `partial-move.ko` 字段语料。其他文件来自前端提交，包含根 Cargo 配置、Rust 工具链声明和编译时引用的标准库。命令在临时目录运行宿主的 `cargo test --locked --offline`，需要本机已有相应工具链和依赖。依赖或源码接口不兼容时，保留 Cargo 的失败状态。完整编译器的诊断与原生执行由各自的固定工件另行重放。 [轮换命令](../../scripts/loan_kernel/replay_phase2_baseline.sh)

固定示例中的宿主，历史前端 `bff0be0eef54f5d18b2581f1d2ee5301ee609570` 和 #533 合入点 `2ff17b9e2c3dcf15f3ff0430eb044db180f8db14` 各通过 25 项。另取仅含字段测试的宿主 `c99b2143e6c6f818998e55e9fdc2400531872d15`，搭配自带三个测试入口的前端修订 `ae8453ba57f8523d1551524a8516118db8c847de`，Cargo 只发现预期的 `fields.rs`，9 项通过。

## P1 首片输入和交接

首片手写输入描述一个正常返回 `Unit` 的函数。局部编号等于声明次序，每个具名 Own 局部只属于函数根作用域。语句和终结点用同一输入源的半开字节区间定位。类型身份引用调用方交付的类型表。本片只接受按词法作用域清理的 MoveOnly 资源；纯内存 MoveOnly、Copyable 和未决能力各自保留身份，遇到使用这些类型的局部时报告范围外。当前适配层用手工事实模拟 Phase 2 交付。

图校验核对引用、区间、整值转移的类型和可达 CFG。结构通过的图才能进入所有权检查。对无环图按拓扑顺序合并“可能持有”和“一定持有”。转移的源要求在所有可达前驱上可用，目标要求在所有前驱上为空。未初始化或已移动源给出带原始访问区间的拒绝；覆盖已有资源是该图合同的错误。只有成功结果能向清理器交付原图和已经检查的操作。初始化程序点标识资源，后续转移只改变持有槽。

开工独立复审核对了 Guide 第 10、11 章和两套 Python 入口。清理器须单独验证同一出口上当前 owner 的逆声明序。Python 路径清理器的动作次序只用于展示，可用于对照路径、身份和次数。重复 Init 的 Python 反例需走清理核对入口。无环路径枚举只用于清理取证，超出预算须返回显式范围结果，不能交付部分计划。

## P1 离线实现与验收

独立 [Rust package](../../scripts/loan_kernel/rust/Cargo.toml) 只依赖标准库。根 workspace 的 `cargo metadata --no-deps` 仍列五个成员，试验 manifest 的同一命令只列试验 package。入口依次是 `graph::validate`、`ownership::analyze` 和 `cleanup::plan` / `cleanup::verify`。每一层只读上一层的成功产物。运行 `cargo test --locked --offline --manifest-path scripts/loan_kernel/rust/Cargo.toml` 可同时重放库测试和 Python 同图对照，宿主需要 `python3`。专用原型工作流已配置同一门禁。

- 同步调用限于已解析的直接函数、按位置传递的具名整值局部、正常返回 `Unit`。实参按源码顺序建立 Shared/Inout 或交付 Own，拒绝保留访问和冲突来源的字节区间。当前层的借用在这次调用返回时结束。
- 清理器在每条返回路径记录当前 owner 和最初的 `Init` 身份。候选漏掉空路径、错绑资源、遗漏、重复或逆序错误均可复现。遇到可达的 `Inout` 调用，所有权检查仍可通过；精确身份清理返回范围外，因为被调方可替换槽内资源。
- [同图对照](../../scripts/loan_kernel/rust/tests/replay.rs)把同一输入交给两套分析，再逐项检查手写预期。覆盖整值和分支、同步调用及冲突锚点、单一合流出口的清理身份，以及重复初始化在 Python 两个入口下的区别。复审发现的空源转移和同锚点诊断择序均已加入回归。

### 从本地持有的普通 class 借用可写字段

离线 IR1 接受由具名 Own 根及已解析的一级普通 class 字段组成的独占 Place。局部绑定可以是 `val` 或 `var`，写权限取决于所选字段的声明。按求值顺序建立的共享和独占借用可同时访问不同字段；同字段或整值与字段重叠时，后一次访问与先前借用冲突。临时、缺少字段声明、嵌套投影和 Reserved 投影仍在此切片之外。[图级回归](../../scripts/tests/test_ir1_reborrow.py)

本轮取本节上方基线表中的三个编译器工件，分别检查同一批 128 个源码与手工中立图。变化项为根绑定、两个字段各自的可写性、两个形参各自的模式、是否同字段，以及位置调用或倒序具名调用。三份工件逐例与图的首判定相符，均有 52 例接受、52 例首报 L0134、24 例首报 L0135。拒绝均核对主位置，冲突另核对先前实参的来源位置。

从仓库根目录执行 `python3 -m scripts.tests.test_ir1_reborrow --compiler /path/to/kovenc`。[原生对照](../../scripts/loan_kernel/differential_cases/owned-field-writeback.ko)在两个本地对象上分别按位置和倒序具名传递参数。三个工件均静态接受并原生退出 0，stderr 为空。两次调用依次输出 `left-one / left-one / new` 与 `left-two / left-two / new`（每项一行），分别观测到 callee 的读值、caller 保留的兄弟字段和写回的字段。经已有 `inout held` 再转借 `&held.right` 的对照在三个工件上仍于 lowering 退出 2，原生写回继续留待验证。

### 方法接收者在实参求值期间的借用

[Rust 接收者检查](../../scripts/loan_kernel/rust/src/receiver.rs)验证一次已解析的同步 `inout` 方法调用。宿主提供已初始化的整值 Own 根、接收者和实参的根身份，以及实参求值与调用激活的源码位置。入口假定涉及的根没有既有活跃借用，实参只产生一个效果。嵌套调用正常返回时结束的共享借用允许激活；交给外层方法的共享借用持续至该方法返回。同一根在预留期间被移动时立即产生冲突。此查询的成功结果只覆盖本次调用的借用关系。

两份 P0 固定编译器分别运行三个现有 `.ko` 样例。结果与 [Rust 源码锚点测试](../../scripts/loan_kernel/rust/tests/receiver.rs)和 [Python 中立图](../../scripts/loan_kernel/ir1_receiver_calls.py)一致。

| 方法调用 | 实测结果 |
|---|---|
| `worker.update(worker.read())` | 内层读取先返回，随后激活接收者，静态检查接受。 |
| `worker.link(worker)` | 激活时仍持有同根共享借用。L0135 主区间为 `296..302`，接收者区间为 `284..290`。 |
| `worker.update(consume(worker))` | 实参求值时移动已预留的根。L0135 主区间为 `306..312`，接收者区间为 `284..290`。 |

重放命令为 `cargo test --locked --offline --manifest-path scripts/loan_kernel/rust/Cargo.toml --test receiver` 和 `python3 -m scripts.loan_kernel.ir1_receiver_calls --compiler <固定 kovenc>`。原生证据限于 `check`。跨块预留、投影接收者和真实 Phase 2 输入需要另外取证。

## P2 控制流测量

[测量入口](../../scripts/loan_kernel/rust/examples/measure_cfg.rs)使用两槽、一个词法资源和串联菱形。每个左臂执行两次整值转移，右臂直接合流。在上述 manifest 上运行 `cargo run --release --locked --offline --example measure_cfg`。下表为 macOS arm64、Rust 1.96.0、七次独立进程的中位数。计时从手写输入构造完毕时开始，仅供这一组图重放比较。

| 菱形数 | 可达块 | 返回路径与清理结果 | 图校验 / 所有权 / 清理（µs） |
|---:|---:|---|---|
| 4 | 13 | 16 条，各清理一次 | 2.67 / 1.67 / 17.96 |
| 8 | 25 | 256 条，各清理一次 | 3.12 / 2.21 / 196.33 |
| 10 | 31 | 1024 条，各清理一次 | 5.42 / 3.54 / 759.67 |
| 11 | 34 | 所有权通过，清理在枚举前报告超限 | 4.79 / 4.17 / 0.88 |
| 1，带可达回边 | 5 | 图校验报告超出 Rust 无环档位 | 1.12 / — / — |

清理预算为 4096 个可达路径前缀，入口和出口都计入。31 个块的图已产生 1024 份路径记录；下一次扩大图级验收应优先测量路径表示的成本。条件析构原生主例在两份固定编译器上重新执行 `check` 和 `run`，四次均返回状态 2 和 `ownership analysis contains deferred codegen facts`。主例继续单独登记。

Rust/Python 全路径清理差分显式使用相同预算。十个串联菱形有 4093 个可达路径前缀；入口前再添三个单后继块，两个实现均交付 1024 条返回路径的动作。添第四块时，两端均报告超限。十一层菱形有 8189 个前缀，Python 在生成动作前即可停止。指定的有限循环轨迹继续单独重放。[同图回归](../../scripts/loan_kernel/rust/tests/replay.rs)

### 指定返回路径的清理成本

对一次反例或已知分支取证时，调用 `cleanup::plan_path(&checked, &path)`。输入是从真实入口到正常返回的完整块序列。先核对每条边和终点，再沿该路径重放已验证操作，按当前持有槽的逆声明序返回资源身份。经过可能替换资源的 `Inout` 调用时返回范围外；其他分支的效果由全图入口单独检查。只有 `cleanup::verify` 会核对候选的全部返回路径、动作和次序。

同一测量入口增加两项计数。全图计数取实际返回的计划中所有路径键的 `BlockId` 元素数；单路径计数取调用者提供的全左路径长度。两列衡量路径表示，堆分配、所有权状态及动作数组的内存开销另计。

| 串联菱形 | 全图返回路径 | 全图路径键中的块编号 | 指定路径输入的块编号 |
|---:|---:|---:|---:|
| 4 | 16 | 144 | 9 |
| 8 | 256 | 4,352 | 17 |
| 10 | 1,024 | 21,504 | 21 |
| 11 | 超出全图预算 | 无计划 | 23 |

在 macOS arm64、Rust 1.96.0 的 release 构建上，七次独立进程的中位数为深度 10 全图 670 µs、全左路径 1.25 µs。两次调用各自交付表中所列的不同覆盖范围。深度 11 的单路径仍交付预期 owner 和初始化点。回归另用两臂产生不同资源、条件消费至空出口的手写图，并在 Rust/Python 条件清理对照中核对两种 Rust 入口。 [定向验收](../../scripts/loan_kernel/rust/tests/selected_cleanup.rs)

### 同一返回块的全路径一致性

需要证明“到达某个出口的所有路径都清理同一批资源”时，用 `cleanup::uniform_returns(&checked)`。每个可达块按拓扑序处理一次，直线后继接管持有槽表，分支复制和合流成本取决于活跃槽数。合流时逐槽比较持有情况与初始化身份，分歧随整值转移传播，也可在消费后消失。到达每个 Return 时，仍存活的各槽身份都必须确定，才能按当前 owner 的逆声明序交付动作。不同返回块可以各有其确定动作。任一返回块仍有路径分歧，或存在可达的不透明 Inout 调用，整次查询报告范围外。需要还原具体分支时使用指定路径入口；需要核对带路径条件的候选计划时使用全图校验器。

在同一份串联菱形上，左臂转移两次后原槽重新持有同一资源，右臂直接保留。因此 10 层与 11 层的全部路径都可证明在唯一出口执行相同的一次清理。添加此入口后的七次本机 release 进程中，中位数如下。计时独立于上表批次，路径计数范围相同。

| 菱形数 | 全图枚举 | 指定全左路径 | 所有路径按返回块合流 |
|---:|---:|---:|---:|
| 10 | 414.96 µs，1,024 条路径 | 0.79 µs，1 条路径 | 1.79 µs，1 个返回块 |
| 11 | 0.38 µs，预检超限 | 0.79 µs，1 条路径 | 1.79 µs，1 个返回块 |

[出口一致性测试](../../scripts/loan_kernel/rust/tests/uniform_returns.rs)按返回块对小图的全量枚举计划分组，核对完整动作序列及分歧判定。

若某个槽只在部分路径持有资源，`cleanup::conditional_returns(&checked)` 可按返回块交付条件动作。每条持有路径须指向同一初始化点。调用方按当前 owner 的占用情况执行 `IfOwned`，始终持有的槽执行 `Always`，两类动作一起按逆声明序排列。若同一槽在出口可能持有两个不同的初始化身份，查询报告范围外。30 个槽各自经过一次独立条件消费时，91 块图有 2³⁰ 条返回路径，回归核对了一个出口的 30 个条件动作，以及选定路径实际保留的 15 个资源。离线占用标志的生成和验证见下文。 [原生对照](ir0-ownership-graph-draft.md#210-同一出口的条件析构验证)

### 同一返回槽的多个初始化来源

`cleanup::return_resources(&checked)` 按出口和 owner 汇总所有可能的初始化点，并报告到达该出口的每条路径是否都持有资源。合流取来源并集，整值转移保留来源，消费移除当前槽。只有查询来源时才保留完整集合。各槽独立汇总，要确定某条具体路径上实际持有的资源组合，可用 `plan_path` 重放。

同一槽经过 30 次可选重初始化，有 2³⁰ 条路径和 31 个可能的初始化点。定向回归核对了这 31 个身份及全路径持有，完整路径计划则命中 4096 个路径前缀预算。重放命令为 `cargo test --locked --offline --manifest-path scripts/loan_kernel/rust/Cargo.toml --test uniform_returns return_resources::`。 [来源查询回归](../../scripts/loan_kernel/rust/tests/return_resources/mod.rs)

在已有重初始化原生对照中，一臂消费原资源后构造替代资源，另一臂保留原资源。两份固定编译器的 `check` 和 `run` 均成功，10 行输出与冻结结果逐字节一致。共同出口先释放无关资源，随后分别释放替代资源或原资源。原始单臂消费主例的原生缺口继续记在 §2.10。 [重初始化样例与预期](https://github.com/Halckon/Koven/tree/dc1dfd8405be99af148323038d7c5f9419266964/scripts/loan_kernel/differential_cases) · [条件析构主例](ir0-ownership-graph-draft.md#210-同一出口的条件析构验证)

### 返回析构的占用标志

`cleanup::return_flags(&checked)` 为至少在一个出口条件持有的槽分配标志，初值为 false。初始化置位，移出和同步调用的 Own 实参清位，整值转移先清来源再置目标。到达出口时按该出口摘要的逆声明序析构，无条件槽直接执行，条件槽读取自己的标志。一个槽有多个可能的初始化点时，实际持有的值只析构一次。输入限正常返回的无环根作用域图。[离线实现](../../scripts/loan_kernel/rust/src/cleanup/flags.rs)

在提交 `1e1c71be2794af4ff4fcd5f46f3e1174b258b9c8` 运行 `cargo test --locked --offline --manifest-path scripts/loan_kernel/rust/Cargo.toml --test uniform_returns return_flags::` 可重放 7 项定向测试。小图按实际路径执行标志写入并核对完整析构顺序；30 次分支合流的图只需为一个槽写一次标志。另在临时测试中用 512 个三前驱组合核对两个出口的来源集合与 2,048 条路径的持有者顺序。[定向测试](../../scripts/loan_kernel/rust/tests/return_flags/mod.rs) · [三前驱输入与独立期望](https://github.com/Halckon/Koven/blob/1c60710fc0cafeaa324fafd8b4bd1b401e7e1997/scripts/loan_kernel/rust/tests/uniform_returns.rs)

用 `cargo test --locked --offline --manifest-path scripts/loan_kernel/rust/Cargo.toml --test replay flag_plan::` 可把 Rust 计划的实际写入和出口动作交给 Python IR2 验证器。去掉 Own 实参的清位会重复析构，误清 Shared 实参或去掉替代资源的置位会泄漏，将条件析构改为无条件会析构未初始化槽。插入标志写入后，诊断仍按原图语句编号指向调用的正常返回块。IR2 对直接 Transfer 报告范围外；具体资源身份与析构顺序由上面的逐路径测试核对。[跨语言重放](../../scripts/loan_kernel/rust/tests/flag_plan/mod.rs)

两份 P0 编译器重新执行了上节的重初始化正例，10 行输出与冻结记录一致。原始单臂消费例和仅在部分消费路径重初始化的变体在两份工件上执行 `check` 与 `run` 均退出 2，原因为 `ownership analysis contains deferred codegen facts`。这两例的原生析构次数与顺序仍待验证。

## 一层 Shared 包装的被调方来源

Rust 的 `return_origin::check` 从 leaf 实际返回的稳定字段出发，核对该字段的实例化归属与结果类型，并对照 leaf 声明的来源形参。对 wrapper 的一或两个正常返回，按每个调用的实参位置映射这同一个字段。全部返回都符合各自的 `from` 声明时，才交付 wrapper 的来源证明。两个 Shared 实参可引用同一个 wrapper 形参。内核只读宿主交付的字段、借用形参身份和完整出口集。
下文的 Rust 语料对照手工提供这些事实，单文件 Phase 2 重放从前端快照提取它们。

[真实语料对照](../../scripts/loan_kernel/rust/tests/wrapper_origins.rs)验证了两个 L0162 的主、关联位置。错误 leaf 返回指向 `119..129` 的字段表达式及 `70..78` 的形参。错误 wrapper 分支指向 `291..311` 的转发调用及 `151..157` 的形参。两个含 caller 的例子共享同一份合法的被调方来源；caller 是否在借用存活时移动该来源，需另外核验。

[单文件 Phase 2 重放](../../scripts/loan_kernel/phase2_replay/tests/origins.rs)的基线为 `ebd4916e4b7ac43ea73509bc9c52b8b94afe7ef7`。检出该提交后运行 `cargo test --locked --offline --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml --test origins`。宿主读出声明的 `from`、实际返回的字段及其可变性，再用每个返回调用选中的形参与实参绑定构造内核输入。分支形态限于尾部布尔形参控制的提前返回和最终返回，使证明与诊断的形参下标可直接对回源码。具名实参可重排。额外语句、其他被调函数和前置或中置的条件形参超出此范围。

两份固定编译器都复现了上文两例 L0162 的主区间与关联区间。修正第二个分支后，两者与离线内核都接受。只将第一个分支改为具名实参并重排，两者与内核都将错误调用定位到 `310..330`，关联声明仍为 `151..157`。两份含 caller 的源码各自获得相同的被调方证明；编译器检查完整文件时，last-use 通过，live-source 在调用方的 `436..442` 报 L0135。

调用方初始化来源的重放提交为 `00aba9c6fa49c961286c3c62e8fbdb9cd762a82a`，沿用以上 `--test origins` 命令。对指定的 `borrow val`，宿主在同一快照中核对被调方证明、初始化调用目标、两个局部实参与它们绑定的形参。last-use 和 live-source 都选中声明 `320..326` 的局部、实参 `409..415` 和字段声明 `17..21`。具名实参换序或两实参指向同一局部时，仍能保留被选中那一次出现的位置。查询限于二实参和当前块内先前声明的普通局部；三实参 guard、调用方最后一次使用与原生执行各自保留独立的验证边界。

以 live-source 为种子，分别改变 wrapper 声明且实际返回的来源形参、两具名实参的先后、每个实参选用的局部，以及读取结果前移动的局部。这五个二值选择组成 32 份源码。初始化查询均指向实际选中的局部和对应实参位置。两份固定编译器各接受 16 例、拒绝 16 例。每个 L0135 的起借标签均与该次查询返回的实参区间相同。

用 P0 两份固定 `kovenc` 重放以下命令，静态差分各 4/4。另将 [last-use 正例](../../scripts/loan_kernel/differential_cases/wrapper-origin-last-use.ko)复制至临时目录分别执行 `kovenc run wrapper-origin-last-use.ko`，两者均退出 2、stdout 为空，报 `native object UnsupportedSource: frontend lowering failed with UnsupportedNode`。此样例的原生输出和执行时来源仍是缺口。

```sh
python3 -m scripts.loan_kernel.ir1_wrapper_origins --compiler <kovenc>
```

### caller 的正常返回与最后使用

`return_origin::caller::check` 消费前述被调方证明，宿主将调用关联到已验证的 wrapper，内核在正常返回边把所选形参映射到 caller 的具体实参和 owner。验证限于单个显式绑定及完整的直线使用序列，移动均为传给已解析 Own 形参的具名 MoveOnly 整值。输入提供每次使用所在的完整语句和显式终止边；零使用绑定的终止边位于 initializer 完成处。同一条只读调用中多次出现绑定时，各实参按源码顺序检查，借用持续到整条调用完成。无关 Shared 实参的调用期借用在正常返回后结束，两个实参指向同一 owner 时仍保留被选中位置的身份。

具名双实参可能按与形参声明相反的顺序出现。`caller::check_with_order` 接收宿主解析的求值顺序，并在调用范围内按该顺序校验两个实参的非空字节区间互不重叠。`Input.arguments` 始终按形参存放，因此即使两个实参指向同一局部，冲突也定位至 `from` 指定的那次出现。原 `caller::check` 沿用声明顺序。

若宿主为一条正常路径交付了词法作用域及其结束事件，`caller::check_at_scope_exit` 可核对该见证。作用域必须包含初始化语句，结束事件恰好出现一次，位置等于半开作用域的末端。结束之前的语句必须在作用域内，结束后可在外部消费来源，再次读取结果或任何跨界语句均使输入无效。合法路径复用同一个移动与借用检查器。前端选择何种终点、宿主是否交付全部分支，分别由对应切片验证。

[真实来源与字节锚点对照](../../scripts/loan_kernel/rust/tests/wrapper_origins.rs)在标准 last-use 样例中核对 `view` 使用后的语句结束位置 460，此后可移动来源。活跃期间移动来源命中 L0135，主区间 `436..442`，来源实参 `409..415`，消费形参 `43..56`。两份固定编译器都接受去掉唯一使用的变体。将来源改为第二个形参并让两个实参引用同一 owner，编译器均将冲突关联到第二处 `417..423`。在成功样例最后再消费一次来源则均命中 L0131，主区间 `493..499`，此前移动 `473..479`，消费形参 `43..56`。这些是静态 `check` 证据。通用 CFG 活性推导与前述原生 lowering 缺口分别保留。

[直线调用方宿主](../../scripts/loan_kernel/phase2_replay/tests/caller_cases/mod.rs)从同一份单文件 Phase 2 快照读取全部语句，再由内核判定。重放提交为 `d52c7043baddfc642898f79501b7e62fed3467d9`，运行 `cargo test --locked --offline --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml`。支持无参 Unit caller、用字面量直接构造的纯 MoveOnly 局部、一个具名 Shared 结果，以及标准 `println(view)` 和已核对函数体的单实参 Own 消费。在该重放提交上，初始化调用的两个实参需按形参顺序求值。遇到分支、插值构造实参、其他消费函数体或未建模语句时，整次重放退出。语料中的最后一次读取结束于字节 460，删去读取后结束于初始化语句末尾的 423。

以 last-use 为种子，分别选择两个 wrapper 形参作为返回来源，让第二个实际参数使用同一或另一局部，再枚举零至三个读取、消费 source 或消费 other 的语句，共 160 份源码。两份固定编译器各接受 72 例、拒绝 88 例。离线内核与两者的首条所有权错误都对齐到错误码、主区间、来源区间和所选形参区间，其中 L0131 有 56 例，L0135 有 32 例。12 份源码的编译器另有后续诊断。

为验证 v1 迁移，另从历史提交 `bff0be0eef54f5d18b2581f1d2ee5301ee609570` 取出 `crates/`、根 Cargo 清单与锁文件及 Rust 工具链文件，再从上述重放提交取出 `scripts/loan_kernel/` 和字段测试引用的 `partial-move.ko`。在干净临时目录运行相同命令，两次均通过 29 项测试。两份前端的类型检查源码不同；这里比较的是单文件名称、类型接口和离线判定。前述 160 例的完整编译器静态对照使用 P0 工件。

在提交 `6b336b66689366414bc5dc49cdb4900c68fe695b` 重放，当前与上述历史前端分别通过 32 项宿主测试。宿主用 Phase 2 的源码实参下标与所选形参下标交付显式求值顺序。把上述 160 份源码的初始化都改为 `nameOf(second = other, source = source)`（别名组用 `second = source`）后，离线判定与两份固定编译器仍各有 72 例接受、56 例首报 L0131、32 例首报 L0135，首报的三个区间逐例相同。读取、消费以及重复绑定的覆盖范围沿用直线宿主；错误的源码顺序或重叠区间仍由内核拒绝。

### 在外层作用域建立借用后经过分支

[分支宿主测试](../../scripts/loan_kernel/phase2_replay/tests/branch_cases/mod.rs)冻结在 `516fbaa67f5dea029940d7cfd9311efec4e8957d`。对带一个 Boolean 形参、返回普通 Unit 的 caller，宿主从同一个已验证的源码块识别绑定后的单层 `if (flag) … else …`，将共同前缀、各臂、共同后缀分别交给词法终点检查。两个结果按 then、else 排列。只有两条正常路径均有完整输入才交付结果。该入口覆盖分支外建立的绑定。

三份原始拒例均复现 L0135，主区间为 `505..511`、`529..535`、`470..476`，共同来源为 `423..429`，共同消费形参为 `43..56`。保留同一输入的起借，在 if 前、then、else 和合流后各自选择无操作、读取结果、消费来源或消费另一个局部，共 256 份源码。两份固定编译器各接受 52 份、拒绝 204 份。每个拒例的首条错误码及三个区间均在宿主对应的路径结果中复现。98 份源码还产生后续编译器错误。两臂先前各发生移动时，宿主保留每条路径自己的移动位置，完整编译器可在合流诊断中选择一个来源。

[臂内起借测试](../../scripts/loan_kernel/phase2_replay/tests/arm_local_cases/mod.rs)在 `14dc3bde84da3246c255c3bff1ece8f601cf540e` 补上第四份原始语料 `caller-arm-local.ko`。运行 `cargo test --locked --offline --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml` 可重放两种绑定位置。固定这套宿主和语料，分别使用主干 `387614cdd27b201846d351a65388621b8ff8ee3f` 与历史 `bff0be0eef54f5d18b2581f1d2ee5301ee609570` 的前端，在干净目录各通过 46 项。若唯一的绑定出现在 then 或 else 的首句，该臂的直线用途沿用精确最后使用。另一臂只给整值检查器交付实际局部上的消费，按声明身份保存结果。两个臂都经过共同后缀。

原例接受。在合流后追加 `consume(source)`，起借臂可正常交付来源，另一臂的重复移动报 L0131，主区间、先前移动和形参区间分别为 `535..541`、`509..515`、`43..56`。在起借臂最后一次读取后立即移动来源也能通过。以起借臂在 then 或 else、起借后零至两条读取或消费、未起借臂与共同后缀各自零或一次整值消费组成 234 份源码。两份固定编译器各接受 104 份、拒绝 130 份。每个拒例的首条诊断及三个区间都由相应路径或 owner 复现，20 份另有后续编译器错误。

### 分支结果的逐路径验收

历史前端 `bff0be0eef54f5d18b2581f1d2ee5301ee609570` 与主干前端 `2ff17b9e2c3dcf15f3ff0430eb044db180f8db14` 分别重放下述宿主，各通过 48 项测试，其中字段 9 项、返回来源及调用方 39 项。

宿主提交 `15b5cf5b9f1a9bb9a2e62853b0366b6d46cf213e` 从上述两个 caller 种子生成相同的 490 份输入。[外层绑定测试](../../scripts/loan_kernel/phase2_replay/tests/branch_cases/matrix.rs)分别核对 then 和 else 的首错见证或词法终点。[单臂起借测试](../../scripts/loan_kernel/phase2_replay/tests/arm_local_cases/matrix.rs)还核对起借方向、最后使用位置和另一臂每个 owner 的结果。将本应拒绝的 else 改为接受，或丢弃另一臂的重复移动错误，两项变异均被相应矩阵检出。

两份 P0 编译器重新执行了全部 490 份静态检查。为单独核对分支，外层绑定取两臂写入相同操作的对照，512 个路径结果中有 160 个接受、288 个 L0135、64 个 L0131。核对起借臂时清空未起借臂，核对未起借臂时将起借臂缩减为绑定声明，两种对照均保留共同后缀。234 个起借路径中有 126 个接受、90 个 L0131、18 个 L0135；234 个未起借路径中有 182 个接受、52 个 L0131。对照中的首错均匹配错误码和三个源码锚点，位置按语句在路径中的作用对应。成功时的借用终点与 owner 状态由宿主断言核对。整程序还能报告同一路径的后续错误。

### 省略 else 的 caller

单层 Boolean `if` 省略 `else` 时，假路径直接执行合流后缀。外层绑定额外生成 64 份源码，臂内绑定生成 39 份。沿用上节矩阵的逐路径预期，核对借用终点、每个 owner 的结果，以及拒绝诊断的主位置、借用来源或首次消费位置、形参位置。既有四份三方语料单独计数。

用 [P0 的三份编译器工件](https://github.com/Halckon/Koven/pull/538) 分别执行这 103 份源码的 `check`。每份工件均接受 41 份，首错为 L0135 的有 39 份、L0131 的有 23 份；62 个首错的三个字节区间均与 Rust 对应路径吻合。16 份还报告后续错误。对 `caller-arm-local.ko` 删除整个 `else` 后，三份工件运行时均只打印一行 `borrowed`。在合流后再加 `consume(source)`，静态检查通过，原生运行均退出 2，报告 `UnsupportedNode`。

### 四份 caller 语料的三方重放

从提交 `0234e3636a628f3e5fae3b174c1587608307eff3` 的仓库根目录运行下列命令。轮换 v1 时只替换编译器路径。报告给出编译器与每份输入的 SHA-256。

```sh
python3 -m scripts.loan_kernel.ir1_caller_branches --rust-replay --compiler /path/to/kovenc
```

每份源码只复制一次。Python 中立图和固定编译器核对整程序判定及拒例位置，Rust Phase 2 宿主另交付 then、else 的借用终点、局部所有者状态或诊断的三个半开字节区间。两份 P0 工件各匹配 4/4，其中 1 例接受，3 例拒绝。前述 490 份变体的抽验另计。

退出 0 表示四例的整程序与逐臂见证均符合预期，1 表示可比较的语义结果有差异，2 表示输入、工具、协议或支持范围未能提供完整观测。省略 `--rust-replay` 可运行原有的 Python 图与固定编译器对照。原型 CI 在 Ubuntu 上运行真实 Rust 宿主和故障用例；固定工件的三方静态检查在本地重放。条件析构的原生验证仍见 [#519](https://github.com/Halckon/Koven/pull/519)。

### 一级字段重借的 Rust 首诊断

在提交 `4603f47d26655c64818857c8496dfa6942dd72f5` 运行 `cargo test --locked --offline --manifest-path scripts/loan_kernel/rust/Cargo.toml --test field_reborrow`。独立的 [field_reborrow 检查器](../../scripts/loan_kernel/rust/src/field_reborrow.rs)接收同一个活跃整值父借用、两个按位置传递的一级字段、字段声明可写性和形参模式。普通 class 身份、父权限在调用期间活跃及直接同步 Unit 调用由宿主证明。六项测试覆盖同字段与不同字段、读写顺序、首个错误、非法来源区间，以及同一字段在不同实例化类型中的身份。

固定较早主干 `bff0be0eef54f5d18b2581f1d2ee5301ee609570` 的编译器（SHA-256 `f581b8de85ea2625a665600a150e4b1ab44623ffb6b26b58dde0a1cdd9277b72`）与 #526 合入点 `387614cdd27b201846d351a65388621b8ff8ee3f` 的编译器（`4b90709355ec458a0170c1c067f02a3bad9cbd3e10136fabc13c0755707dbe52`）。用两份工件分别检查 64 份 `String` 字段源码，变化项为父借用模式、两个字段的可写性、两个形参各自的模式和第二个实参选中的字段。另以源码锚点向 Rust 检查器交付相应的声明与调用输入。每份编译器均有 21 例接受、37 例首报 L0134、6 例首报 L0135，首条错误码及主位置、来源、所选形参三个区间与 Rust 逐例一致。较早实参为 Inout 时，L0135 的来源只覆盖其 `&`；为 Shared 时覆盖完整字段表达式。

11 例在完整编译器中另有第二条 L0134。Rust 接口只交付首条拒绝。本片验收限于静态判定和来源位置；字段写入及条件析构的原生效果分别保留原有验证缺口。

## P2 扩展证据与迁移边界

三个扩展先用现有 Python 分析入口和固定编译器取证，保持与 Rust 切片的独立性。下列命令从仓库根目录运行，末尾均追加 `--compiler <kovenc 路径>`。使用的两份工件见 P0 首轮验证表。扩展用例单独计数。

| 切片 | 重放入口 | 可观察结果 |
|---|---|---|
| 一层具名包装的 Shared 来源 | `python3 -m scripts.loan_kernel.ir1_wrapper_origins` | 手写 leaf 函数体和包装函数各正常返回的实参绑定。正确转发允许移动无关实参、最后使用后移动来源。错 leaf 和错包装分支命中 L0162，提前移动来源命中 L0135。两份编译器各 4/4，三个负例核对主、关联区间。 |
| 循环词法资源 | `python3 -m scripts.tests.test_ir1_loop_resources` | 先用原 CFG 检查所有权，再核对完整路径并沿原块追踪 owner，按初始化语句和当轮出现序号区分实例。带真实 `deinit` 的 0、1、2 轮共 15 行输出在两份编译器上与原生逐行相符。遗漏、重复、错轮、错 owner 均有反例。 |
| 普通字段的值用途 | `python3 -m scripts.loan_kernel.ir1_field_moves` | 普通非 Copyable 字段移出按 Guide v0.47 拒绝 L0132。复制字段保留整个 owner，消费整值后本函数的清理义务为零，此后再读字段命中 L0131。两份编译器各 4/4，两个拒绝均核对主位置和两个关联标签。析构义务在图上核验。 |

Rust 的 `field_values::check` 复用已解析的类型能力，按实例化 owner、字段和所选形参的声明身份检查单个已初始化参数的直线值用途。宿主只传入整值或一级投影，嵌套投影的识别留在宿主。两个声明即使同为 Copyable，其类型索引也须匹配。字段复制保留整个 owner，整值作为 Own 参数传递后记为已交付。此切片只报告这两种去向。四个真实样例中的 `Resource` 都没有声明 deinit，纯 MoveOnly 的具体 ASAP 清理位置需要另行分析。

[四份源码的 Rust 对照](../../scripts/loan_kernel/rust/tests/field_values.rs)直接引用已有语料，手工提供声明身份并核对源码字节。两份固定编译器各有两个接受和两个拒绝。L0132 的主区间、字段声明、所选形参分别为 `182..187`、`45..50`、`79..97`。L0131 的主区间、此前整值移动和当前形参分别为 `234..240`、`212..216`、`130..144`。基线迁移协议中的独立宿主另用真实 Phase 2 声明身份重放这四例。

字段探针要求声明和操作数的源码区间非空，直线用途按源码顺序排列。将上例 `212..216` 的整值移动与 `234..240` 的字段读取对调，Python 返回 `invalid-input`，Rust 返回 `Failure::Invalid`；二者均在检查移动语义前发现输入错序。相邻用途允许首尾相接，各声明的位置独立核对。Python 的手写输入只提供区间，Rust 会另外核对输入源长度。 [输入回归](../../scripts/tests/test_ir1_field_moves.py)

指定轨迹的 Python 重放只做一次整图所有权检查。路径校验通过后，在每个槽上保留当前实例，关闭仍有资源的槽时记录析构事件。在 macOS arm64 的 Python 3.15.2 上重放同一循环样例，输入图和路径在启动 `tracemalloc` 前构造，各跑三次取峰值中位数。2048 轮（4098 步）的 Python 分配峰值从 34.70 MiB 降至 0.50 MiB，全部 2048 个事件逐项相同。8192 轮产生 8192 个事件，峰值为 2.14 MiB。

在 Python 既有工作列表上计数，带词法资源的循环样例求值 3 个块，#518 的回边拒绝样例求值 7 次、合流状态增长 3 次。循环前串联 1、4、8 个菱形分别求值 6、15、27 次；这些图的最大工作队列均为 2。有限轨迹只证明对应运行。一般循环清理、跨 Unit 包装、生产阶段接入，以及提交生产 ADR 的准入条件留待后续阶段。

### 跨文件 Shared 返回的 v1 静态基线

[双文件项目](../../scripts/loan_kernel/differential_cases/wrapper-origin-project/project.toml)将 `Holder` 和 `leaf` 放在 `lib` 包，`app.nameOf` 显式导入两者。从项目副本的根目录运行 `"$KOVENC" --message-format=json check --project project.toml`。每个反例从干净副本只改表中一处。区间均为所在文件内的半开字节区间。

| 输入 | 退出码 | 主诊断 | 声明来源标签 |
|---|---:|---|---|
| 原样，两个分支均返回 `leaf(second, source)` | 0 | 无输出 | — |
| 仅将包装函数最后一行的调用改为 `leaf(source, second)` | 1 | L0162，`src/app/Wrap.ko` 204..224 | 同文件 64..70，即 `source` |
| 仅将叶函数体的 `selected.name` 改为 `spare.name` | 1 | L0162，`src/lib/Leaf.ko` 131..141 | 同文件 82..90，即 `selected` |

再把两个源文件分别改名为 `src/app/Same.ko` 和 `src/lib/Same.ko`，在各自干净副本重放三例。负例各产生一条诊断，主位置和标签均指向对应包内的完整相对路径，字节区间与表中一致。使用 P0 记录的三份编译器工件（SHA-256 前缀依次为 `4b907093`、`f277132a`、`f581b8de`），每份六次，共 18 次项目静态检查。

离线 Rust 查询 `return_origin::check_units` 接受两份源码长度和已解析的声明、实参绑定及返回位置。它按所属文件验证每个区间。错叶函数时主区间与来源标签属于 leaf，错实参时两者属于 wrapper。宿主负责把这两个角色映射到文件身份，并确保字段声明来自 leaf 文件。原单文件入口仍为后续调用方查询交付借用证明。 双文件调用方可用 `prove_units` 取得绑定到同一份已校验输入的证明，再用 `caller::check_in_wrapper` 验证与 wrapper 同文件的调用方事件及消费形参。叶函数字段位置属于 leaf，调用方的位置均以 wrapper 长度为界。原 `check_units` 继续提供仅判定的入口。

在仓库根目录运行 `cargo test --locked --offline --manifest-path scripts/loan_kernel/rust/Cargo.toml --test cross_unit_origins`。测试手工提供双文件项目的类型与绑定事实，核对上述正反例、两文件中的相同数字区间，以及在另一文件长度内有效的越界区间。从真实双文件源码产生同一查询的命令为 `cargo test --locked --offline --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml --test origins project_`。离线宿主读取调用方传入的 `src/` 下两份 `.ko` 字节文本和项目相对路径，在同一份名称与基础类型快照中选择函数。按每个声明的源码单元读取 AST、已解析的调用目标和形参与实参绑定，并将诊断中的文件角色映射回完整相对路径。该切片要求字段与叶函数在同一文件。清单读取和文件系统发现由提供输入的一侧完成。

在上述三种语义输入上，分别变化文件名布局、是否改名并加入中文注释、是否用反序具名实参，共得到 24 个项目。三份 P0 编译器各运行 24 次静态检查。每次用相同源码按两种文件顺序投影，144 次对照的判定、文件路径、主区间与声明区间均一致。

固定宿主提交 `2d04b0aecdaf6d57ae87b2a974a6625b1d30d09e`，用上述 `replay_phase2_baseline.sh` 分别载入前端提交 `bff0be0eef54f5d18b2581f1d2ee5301ee609570` 和 `5332497758fc8837760ee8a96ae14bc1574d9d99`。两次均通过字段 9 项、来源 18 项，零跳过。

### 跨文件返回借用在调用方的最后使用

在双文件项目的临时副本用 [Caller.ko](../../scripts/loan_kernel/differential_cases/wrapper-origin-project/Caller.ko) 替换 `src/app/Wrap.ko`，运行 `"$KOVENC" --message-format=json check --project project.toml`。叶函数与字段在 `lib`，表达式体包装函数、零参调用方和 Own 消费函数在 `app`。基线在最后一次 `println(view)` 前移动无关对象，随后移动实际来源，静态检查接受。只交换两次 `consume` 的实参就得到 L0135，主位置指向过早的移动，两个标签分别指向初始化调用的实际来源和所选 Own 形参。

离线宿主从同一快照取得这些绑定和全部直线语句，将双文件来源证明交给调用方查询。逆序具名实参仍按所选形参决定来源。消费函数必须在 wrapper 文件内；其他文件的形参区间不能当作本文件位置。仓库根目录运行 `cargo test --locked --offline --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml --test origins project_caller_cases`。

在两个包都使用 `Same.ko` 的布局下，更换来源对象、实参顺序写法以及用途（正常最后使用、提前移动、未使用、重复读取），共 16 个项目。三份固定编译器各接受 12 例、拒绝 4 例。宿主按两种文件顺序重放，96 次的接受或拒绝均与 v1 一致。12 次 v1 拒绝均核对三个区间的完整文件路径与字节坐标。成功例的结束位置另外对照源码中的最后一次读取语句末端，未读取时对照初始化语句末端。 三份编译器另执行了全部 36 个接受项目。未使用时 stdout 为空，使用一次或两次时分别输出一行或两行所选对象的字段值，全部退出 0，stderr 为空。

### 双出口包装函数的调用方借用

用同一项目中 `src/app/Wrap.ko` 的双出口 `nameOf` 替换 `Caller.ko` 中的表达式体版本，在调用处传入字面量 `true` 或 `false`。宿主先验证两个返回出口均借用约定的来源，再按 Phase 2 选中的形参绑定调用方对象。未选出口返回另一对象仍会使来源证明失败。调用表达式（例如有打印副作用的 `decide()`）超出本切片。运行上一节的 `project_caller_cases` 命令可复验这些边界。

交换两个来源对象，组合位置调用和六种具名顺序、两个布尔值、最后使用前后两种移动时机，共 56 个项目。三份固定 `kovenc` 各接受 28 例、以 L0135 拒绝 28 例。宿主把同名源文件按正逆两种顺序载入，336 次重放均与 v1 静态判定一致。拒例逐一核对移动、借用来源和所选形参的文件路径及字节区间，正例的结束位置另与源码最后一次读取核对。条件包装函数的原生运行缺口和 #519 的条件析构各自保留原记录。

### 双文件包装与调用方分支的组合

若调用方先调用上述双出口包装函数建立借用，再由自己的 Boolean 形参进入一个显式 `if/else`，项目宿主可按 then、else 顺序分别返回结果。两条路径均重放分支前及合流后的语句，使用包装函数所在文件的长度校验区间，外层借用的结束点为调用方块的闭括号。一臂已经出现合法的冲突时，另一臂中超出范围的语句仍会阻止发布部分结果。臂内才建立借用的项目不在此入口范围。定向回归可运行 `cargo test --locked --offline --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml --test origins project_caller_cases::branches`。

将已有 caller 分支语料接到双文件包装上，分别在左臂、右臂或共同后缀移动借用来源，并以仅移动无关对象作为正例。交换两个 owner，组合两种布尔字面量及位置或逆序具名调用，共 32 个项目。四份固定 v1 工件各接受 8 例、以 L0135 拒绝 24 例，三处诊断区间均指向正确文件及字节。宿主按两种同名文件顺序读取，64 次查询的 128 条路径均对齐各自的结束位置或冲突锚点。v1 只报告项目级结果，逐臂预期另按各自执行的源码语句核对。

用 `728508a6` 工件运行八个静态接受项目，每个项目对照三处源码：包装函数为条件双出口或表达式体 `= leaf(second, source)`；调用方在两个臂各读一次或改为一次直线读取；`consume(own h: Holder)` 的函数体为 `println(h.name)`、`println("taken")` 或空体。保留从 `main` 发出的 `probe(true)`、`probe(false)` 两次调用。在该临时项目运行 `"$KOVENC" check --project project.toml` 后运行 `"$KOVENC" run --project project.toml --entry app.main`。96 次静态检查均通过。

| 包装函数 | 消费函数打印字段 | 消费函数打印字面量 | 消费函数为空 |
|---|---|---|---|
| 条件双出口 | 16 次退出 1 | 16 次退出 1 | 16 次退出 1 |
| 表达式体 | 16 次退出 1 | 16 次退出 0 | 16 次退出 0 |

64 次失败均无 stdout，报告 `frontend lowering failed with UnsupportedNode`，失败节点尚未定位。32 次成功均打印了两次所选来源的字段值，打印字面量的消费函数还在每次读取之后输出 `taken`。这些输出验证借用读取的值，消费对象的析构次序仍需单独观测。在历史三份工件上各抽取一个使用逆序具名实参且选择第二个局部对象的项目，全部十二种组合与上表一致。

### 一层 Shared 包装的原生对照

以 [last-use 正例](../../scripts/loan_kernel/differential_cases/wrapper-origin-last-use.ko) 为输入，两份 P0 固定编译器都接受静态检查。原样运行均退出 2，stdout 为空，报 `frontend lowering failed with UnsupportedNode`。保留同样的 owner 构造、两次消费和字段打印，即使去掉借用返回函数、将 `println(view)` 改为直接读取字段，仍可观察到相同的工具错误。仅凭这条错误不能定位失败的 lowering 节点。

[原生重放入口](../../scripts/tests/test_ir1_wrapper_origins.py)在临时目录把 `consume` 的函数体从打印 `h.name` 改为打印固定的 `"taken"`。对照保留一层 wrapper、稳定字段、显式结果绑定，以及最后使用前后各一次整值交付。交换 wrapper 两个 caller 实参时，同时调整两次消费的 owner。两份固定编译器和离线判定分别重放两种顺序，四次原生运行均退出 0、stderr 为空，标准输出逐字节吻合。

| wrapper 实参 | 使用前、后消费的 owner | 原生输出顺序 |
|---|---|---|
| `source, other` | `other`、`source` | taken → borrowed → taken |
| `other, source` | `source`、`other` | taken → other → taken |

从仓库根目录运行 `python3 -m scripts.tests.test_ir1_wrapper_origins --compiler <kovenc>`。这两次成功取证单独计数。原样例的工具错误继续保留；这里的运行结果只覆盖使用固定标记的消费函数。

本轮本地验收在 macOS arm64 上通过 Rust 25 项单元测试、5 项宿主集成测试、rustfmt 和全 target Clippy。专用工作流列出的 Python 39 组测试在 3.9.6 和 3.12.13 上各通过 360 项，均无跳过。以上为本地结果。

## 普通可变资源槽的覆盖赋值对照

[原生样例](../../scripts/loan_kernel/differential_cases/cleanup-live-replacement.ko)区分三个正常执行路径。覆盖活槽时，右值工厂先打印 `evaluate fresh`，旧实例随后在 `join` 前析构。跳过赋值时，旧实例保留到共同出口，在后声明的 `sibling` 之后析构。第三条路径的右值把目标旧实例交给 Own 参数，旧实例在 `consume` 与 `handoff finished` 之间析构一次，出口只回收 sibling 和替代实例。[Guide 的赋值与析构规则](../guide/10-ownership-borrowing-drop.md)

上文 P0 记录的两份 macOS arm64 编译器均按二进制 SHA-256 核实。两者执行 `kovenc check` 均静默退出 0，执行 `kovenc run` 均退出 0，stderr 为空，stdout 逐字节匹配[17 行预期](../../scripts/loan_kernel/differential_cases/cleanup-live-replacement.stdout)。在临时目录复制样例后可用以下命令重放，其中 `kovenc` 指向对应的固定工件。

```sh
kovenc check cleanup-live-replacement.ko &&
  kovenc run cleanup-live-replacement.ko > actual.stdout &&
  diff -u cleanup-live-replacement.stdout actual.stdout
```

这组记录独立于 #518 的十例分母。它验证上述具体函数的正常返回；原始条件消费样例的原生缺口仍见 #519。

## Rust 回边上的整值可用性

`ownership::check_flow(Input)` 复用结构与类型能力校验，在允许回边的 CFG 上检查整值操作和直接同步调用。工作列表区分尚不可达的块与入口的全空状态。前驱状态在槽上有分歧时记为“可能持有”，直到所有可达入口稳定后，再检查覆盖、不可用访问及借用冲突。没有可达 Return 的循环也检查其可达操作。成功结果只证明本档位的可用性，循环析构仍需动态资源身份证据。`plan`、`plan_path` 和 `uniform_returns` 通过无环入口 `graph::validate → ownership::analyze → Checked` 取得清理资格。含回边的有限轨迹使用下节的独立入口。

从 `scripts/loan_kernel/differential_cases/` 对下列文件运行 `<kovenc> --message-format=json check <文件名>`。用 P0 的两份固定二进制分别重放，二者结果相同。Rust/Python 测试各自检查同一份手写控制流，借用源码位置只用于诊断锚点。档位限于具名词法资源、整值消费和同步 Unit 调用；fresh 样例的循环局部仅抽取每次初始化和同轮消费。

| 输入 | Rust 与 Python 可用性 | 固定编译器的实际结果 |
|---|---|---|
| `flow-loop-fresh.ko`，每轮创建新资源并消费 | 接受 | `check` 退出 0。 |
| `flow-loop-consumed.ko`，消费外层槽后回到循环头 | 拒绝。首条诊断位于体内参数 `221..226` | 退出 1。两条 L0131 的主区间为 `221..226` 和出口的 `246..251`。Rust 对外返回首条拒绝。 |
| `flow-loop-restored.ko`，消费后重新初始化外层槽 | 接受 | 退出 2，报告 `ownership analysis contains deferred codegen facts`。保留为工具错误，v1 接受性未验收。 |

独立复审用三槽具体占用状态逐步探索 120,000 张小图，覆盖 84,044 张含可达环的图及 35,956 张 DAG。合法、错图、拒绝与冲突位置均与 Rust 判定一致。上述三份源码仅验证静态 `check`；0/1/2 轮的原生析构轨迹属于单独的 P2 循环实验。

### 回边与声明槽宽的 Rust 测量

[measure_flow](../../scripts/loan_kernel/rust/examples/measure_flow.rs) 构造一条到 Return 的链。入口初始化槽 0，块 1 消费它并立即重新初始化，出口消费最后的值。循环版本在倒数第二个块额外添加一条回到块 1 的边。两种图的全部块均可达，执行语句只用一个槽；扩大声明槽数时保持 CFG 和语句不变。

`loop-flow` 和 `dag-flow` 分别在循环图和无环图上调用 `ownership::check_flow`；`dag-analyze` 在同一无环图上依次调用 `graph::validate` 与 `ownership::analyze`。计时含结构校验、所有权分析及释放输入和阶段产物，排除构图与打印。RSS 是独立进程从启动到退出的峰值，包含输入、分配器及运行时。

| 可达块 | 声明槽 | 循环 check_flow（ms / MiB） | DAG check_flow（ms / MiB） | DAG validate + analyze（ms / MiB） |
|---:|---:|---:|---:|---:|
| 2,048 | 2,048 | 0.976 / 9.88 | 1.041 / 9.88 | 0.219 / 2.02 |
| 4,096 | 4,096 | 4.162 / 34.23 | 4.203 / 34.23 | 0.642 / 2.41 |
| 8,192 | 1 | 0.836 / 2.73 | 0.868 / 2.75 | 0.539 / 3.03 |
| 8,192 | 8,192 | 16.818 / 131.11 | 21.255 / 131.11 | 3.400 / 3.19 |

在 macOS 26.6.2 arm64、Rust 1.96.0 release 上，每格耗时和峰值各取七个独立进程的中位数。以上数据使用 `ca3150dcd347300719af97569c7c0fa8ad80a340` 的所有权实现，全部声明均为根作用域槽。该实现为每个可达块保存两组入口状态，分别表示值可用性与存储是否开放。8,192 块、8,192 槽的两条 `check_flow` 路径峰值均为 131.11 MiB。加入显式存储寿命前，`b56d3e16dd13e7c7344a0b389c90baac0524b83f` 上的同形宽槽循环实测为 66.66 MiB。这组数据可供后续改动状态存储时复测；块数乘槽数表示逻辑状态格数，实际内存证据来自进程采样。

在提交 `b3a409f1895ddd476eb78eeb0fa2bf45eea972f1` 的独立检出中，从 `scripts/loan_kernel/rust/` 运行以下命令可重放上表的宽槽循环。该提交同时包含本表使用的所有权实现和测量程序。替换 `case` 中的入口、块数及槽数即可重放表内其他组合。示例逐次输出入口、块数、槽数和纳秒数，下面的 macOS 采样同时读取子进程峰值 RSS 并汇总。

```sh
cargo build --release --locked --offline --target-dir target --example measure_flow
python3 - <<'PYTHON'
import os, statistics, subprocess

case = ["loop-flow", "8192", "8192"]
times, peaks = [], []
for _ in range(7):
    with subprocess.Popen(["target/release/examples/measure_flow", *case],
                          stdout=subprocess.PIPE, text=True) as child:
        _, status, usage = os.wait4(child.pid, 0)
        child.returncode = os.waitstatus_to_exitcode(status)
        if child.returncode:
            raise SystemExit(child.returncode)
        times.append(int(child.stdout.read().split()[-1]) / 1_000_000)
        peaks.append(usage.ru_maxrss / 1_048_576)
print(statistics.median(times), "ms", statistics.median(peaks), "MiB")
PYTHON
```

### 共享入口状态的适用范围

每个可达块仍保存独立的逻辑入口状态。值可用性和存储开闭分别使用引用计数向量；同一组事实可由多个块共同读取。写入新值或合流使该槽首次变成“可能”时才复制对应向量。最终诊断遍历仍检查所有可达操作和正常出口的存储寿命。

以下 A/B 在同一台 macOS arm64 主机、Rust 1.96.0 release 上完成。基线为上节可直接重放的 `b3a409f1895ddd476eb78eeb0fa2bf45eea972f1`，每格取七个独立进程的中位数。复测新增的密集场景时，将本版 `examples/measure_flow.rs` 放到该基线的独立检出，两版本用同一个驱动、编译参数和上一节的 RSS 采样命令。将 `case` 的入口及尺寸替换为表中各行。

| 入口与声明槽数（均为 8,192 块） | 基线时间 / 峰值 RSS | 共享后时间 / 峰值 RSS |
|---|---:|---:|
| `loop-flow`，8,192 槽，循环体大部分块为空 | 15.554 ms / 131.125 MiB | 0.151 ms / 2.375 MiB |
| `loop-values`，8,192 槽，每块改变值状态 | 15.482 ms / 131.531 MiB | 6.466 ms / 67.391 MiB |
| `loop-storage`，8,192 槽，每块改变值和存储状态 | 15.776 ms / 132.188 MiB | 15.544 ms / 132.672 MiB |
| `loop-storage`，2 槽，每块改变值和存储状态 | 1.204 ms / 3.812 MiB | 1.313 ms / 4.297 MiB |

每块都改变两组事实时仍需保留两组独立快照，小槽表的引用计数和分配开销在该输入上使耗时、峰值均有增加。相同机器上，原有 `dag-analyze` 宽槽对照从 2.286 ms / 3.172 MiB 变为 0.226 ms / 3.156 MiB。逐块改变值的同形 DAG（`dag-values-analyze`）从 2.508 ms / 3.578 MiB 变为 0.375 ms / 3.562 MiB。此处只测离线所有权入口，覆盖比例和生产预算另需真实工作负载。

## 有限循环轨迹的动态资源身份

在同一输入上重放多条有限轨迹，可先用 `cleanup::trace::Replay::new(&input)` 检查整图。返回值借用这份输入；每次 `replay(path)` 或 `verify(path, candidate)` 都重新检查完整路径、处理所选调用效果并从头计数动态实例。一次性入口继续自行校验整图。

以下历史测量固定在引入显式存储寿命之前的提交 `dbccf492ff57b27cbf60e8b3fdf0ae2c158d3b7b`。以本节 `trace_handoffs` 的 0、1、2 轮三条路径为一组，每组的复用计时包含一次整图检查。macOS arm64 release 构建的七个独立进程交替测试两种入口，先核对完整事件，再计时。原 4 块图每组的中位耗时由 3.906 µs 降至 1.904 µs（每进程 30,000 组）；加入 513 个可达且这三条路径均未经过的块后，由 164.826 µs 降至 57.357 µs（每进程 500 组）。每次具体重放仍分配自己的块访问计数表。

`cleanup::trace::replay` 先验证整个 CFG 的所有权，再核对选定的有限入口至 Return 块序列。每个实例以初始化块、语句序号和该处在轨迹上第几次执行标识。Transfer 保留实例并更新持有槽；Move 和 Own 记录对外交付，Own 还保留实参序号。返回处为仍持有的实例按 owner 逆声明序记录本地清理义务。`trace::verify` 核对候选事件的次数、实例、持有槽、轨迹步、语句、实参和顺序。所经 Inout 的替换效果继续单独报告范围外。

[原生样例](../../scripts/loan_kernel/differential_cases/loop-resource-handoffs.ko)每轮构造一个带编号资源，转移后交给 Own 参数；另一个编号 0 的资源留在调用方。已知的 sink 打印接收编号，资源析构打印释放编号，调用方恢复执行后打印 back。按 0、1、2 轮运行时，两份固定编译器各自以状态 0 结束，24 行标准输出逐字节相同。每轮交付的实例在 back 之前析构，调用方持有的资源在 exit 之后析构。这项析构时机证据属于该 sink 的实际执行。循环体内具名局部的本地析构由下一节单独验证。

从独立 Rust package 目录运行下列命令，可重放同一组轨迹并与已冻结的原生观测逐字节比较。重新采集时，将样例复制至临时目录，用对应完整提交和二进制 SHA-256 已核实的 `kovenc run loop-resource-handoffs.ko` 获取标准输出。

```sh
cargo run --quiet --locked --offline --example trace_handoffs |
  diff -u ../differential_cases/loop-resource-handoffs.stdout -
```

[故障测试](../../scripts/loan_kernel/rust/tests/finite_trace.rs)覆盖跨轮转移、错轮身份、错 owner、遗漏、重复、同次调用的多个 Own 实参和空路径错误优先级。独立解释器另核对了 511 条分支轨迹和 8,705 个动态实例。指定轨迹的结论只覆盖本次执行路径。

### 有限轨迹核验的峰值内存

`verify` 按执行次序将实际事件与候选逐条比较。候选失配后继续检查所选路径，因此路径后段遇到不透明 Inout 时仍报告该操作超出范围。调用者持有候选和路径，每次核验还保存块访问次数与当前持有的实例。`replay` 仍返回完整的事件序列。

[测量样例](../../scripts/loan_kernel/rust/examples/measure_trace_verify.rs)使用三个块、一个根，每轮构造并移交一次。样例按轮次独立构造候选事件。用提交 `e15a4283f31f65132e789b293f51cd0c55bd6938` 的同一份样例分别链接旧内核 `38fe8c6777b50ef1fd0dc6169819e17f5f546e5b` 和该提交的内核。在 macOS 26.6.2 arm64、Rust 1.96.0 release 上，每格取七个独立进程的中位数。计时只覆盖已准备的 `Replay::verify`，峰值 RSS 包含整个进程及候选、路径。

| 轮次 / 事件数 | 旧核验耗时 | 逐事件核验耗时 | 旧峰值 RSS | 逐事件峰值 RSS |
|---:|---:|---:|---:|---:|
| 100,000 | 7.70 ms | 5.01 ms | 16.67 MiB | 8.44 MiB |
| 1,000,000 | 82.53 ms | 49.20 ms | 133.42 MiB | 70.25 MiB |

从独立 Rust package 目录运行 `cargo build --release --locked --offline --example measure_trace_verify`，再运行 `/usr/bin/time -l target/release/examples/measure_trace_verify 1000000`。旧基线需从上述样例提交复制这一个示例文件，再用同一构建命令。此组数值只覆盖成功返回的单根循环。

## 循环体内的显式存储寿命

Rust 中立输入用 `Local.scoped` 区分根槽和显式寿命槽。根槽从函数入口开放，显式槽从关闭状态开始。整图工作列表独立合并存储开闭和值的可用性。每个操作数都要求存储已开放，显式槽在正常返回前必须关闭。这样即使一条分支上的槽开放但仍为空，而另一条上从未开放，也能在合流后的访问处发现错图。仅某一臂初始化时，两个分支都可以关闭已开放的存储，只有实际持值的分支产生析构义务。

有限路径重放按输入中的 `StorageDead` 顺序记录持有槽、动态实例及具体语句位置。它信任中立输入给出的词法边界次序；从源码导出或独立核对嵌套作用域的关闭顺序仍待验证。旧 DAG 返回清理接口遇到可达的显式边界会报告 `Unsupported`，避免遗漏中途析构。此处只验证具名整值资源和正常控制流。

复用[循环内转移原生样例](../../scripts/loan_kernel/differential_cases/loop-resource-transfer.ko)和[Python 轨迹用例](../../scripts/tests/test_ir1_loop_resources.py)。在 0、1、2 轮中，Rust 在每次转移目标关闭时各记录一次本轮资源的析构，转移源关闭时没有重复事件。两份固定编译器运行同一源码均退出 0，两者的 15 行输出与 Python 预期及 Rust 示例逐字节一致。在独立 Rust package 目录执行以下命令即可重放。

```sh
cargo run --quiet --locked --offline --example trace_scoped_loop |
  diff -u ../differential_cases/loop-resource-transfer.stdout -
```

[定向回归](../../scripts/loan_kernel/rust/tests/scoped_storage.rs)同时验证了混入上一轮身份会被拒绝、交给 Own 形参后关闭空槽不重复析构，以及条件初始化路径的清理差异。后两项属于中立输入测试。原生观测只覆盖上述固定样例。

独立具体状态解释器比较 150,000 张小图，覆盖 467,272 个具体状态，其中 87,160 张图没有可达 Return。整图判定、69,922 条选定正常路径的结果及旧 DAG 入口的适用边界均与 Rust 一致。

### 显式存储寿命的全部无环返回路径

`cleanup::trace::all_returns(&input)` 将每条完整块路径映射到按执行顺序排列的事件。路径中途的整值交付和存储关闭都保留语句位置、当前 owner 和初始化点；返回时记录根槽的清理义务。没有事件的路径也有独立条目。结构校验覆盖不可达块。入口仅沿可达边检查环，对可达图完成所有权检查，再按全图路径预算和调用效果预检。可达的不透明 Inout 会使整个查询报告范围外。旧 `graph::validate → analyze → plan` 继续限定于只需要返回动作的输入。

入口与返回都计入 4096 个路径前缀的预算。十个串联菱形中，每个左臂构造并在离域时清理一个资源，同时一个根资源活到出口。实测得到 1024 条路径、21504 个路径键块编号和 6144 条事件。第十一个菱形在枚举前报告超限。前缀预算限制控制流展开规模，每块的语句数和实际输出事件量另计。运行 `cargo test --offline --locked --manifest-path scripts/loan_kernel/rust/Cargo.toml --test all_return_traces` 可重放这些边界。 [定向回归](../../scripts/loan_kernel/rust/tests/all_return_traces.rs)

对固定的嵌套词法作用域样例，手写图自动枚举出提前返回与正常返回两条路径。依照源码调用次序，将事件对齐到打印位置，两份固定编译器的 15 行原生输出均逐字节吻合。调换提前返回臂的两个关闭点后，输出顺序对照失败。此例以宿主已提供的存储边界为输入。 [中立图与打印位置](https://github.com/Halckon/Koven/blob/10e292bbe3f934c9af6302657b5d5572810f4a2f/scripts/loan_kernel/rust/tests/nested_exits.rs) · [原生源码](https://github.com/Halckon/Koven/blob/10e292bbe3f934c9af6302657b5d5572810f4a2f/scripts/loan_kernel/differential_cases/nested-lexical-exits.ko)

在包含本入口的临时检出中，以下命令取出固定样例的测试和预期。它保留原测试的资源、打印位置及关闭顺序变异，将两条手工指定的单路径查询换成一次全图查询，再按源码调用顺序读取结果。固定样例提交需在本地 Git 对象库中可读。

```sh
git restore --source=10e292bbe3f934c9af6302657b5d5572810f4a2f -- \
  scripts/loan_kernel/rust/tests/nested_exits.rs \
  scripts/loan_kernel/differential_cases/nested-lexical-exits.stdout
python3 - <<'PYTHON'
from pathlib import Path
test = Path("scripts/loan_kernel/rust/tests/nested_exits.rs")
source = test.read_text()
loop = "    for path in [&[0, 2, 3, 4][..], &[0, 1]] {"
single = "trace::replay(cfg, path).unwrap()"
assert source.count(loop) == source.count(single) == 1
source = source.replace(loop, "    let mut traces = trace::all_returns(cfg).unwrap();\n    assert_eq!(traces.len(), 2);\n" + loop)
test.write_text(source.replace(single, "traces.remove(path).unwrap()"))
PYTHON
cargo test --offline --locked --manifest-path scripts/loan_kernel/rust/Cargo.toml --test nested_exits
```

## 嵌套作用域的正常离域与提前返回

[原生样例](../../scripts/loan_kernel/differential_cases/nested-lexical-exits.ko)在函数根声明 root，外层声明 a、b，内层声明 c、d。正常路径离开内层后才声明 tail。提前返回路径直接从内层退出函数。两份固定编译器分别执行同一源码，都以 0 退出且标准错误为空，[15 行标准输出](../../scripts/loan_kernel/differential_cases/nested-lexical-exits.stdout)逐字节一致。

| 路径 | 观测到的输出顺序 |
|---|---|
| 正常离域 | fallthrough → d → c → after-inner → tail → b → a → after-outer → root |
| 提前返回 | early → d → c → b → a → root |

[Rust 测试](../../scripts/loan_kernel/rust/tests/nested_exits.rs)按手写中立图上的事件定位构造点、持有槽和析构位置，两条路径均与原生观测逐行相符。交换提前返回时两个内层槽的关闭顺序，存储仍合法，原生对照能检出错误。[Python 对照](../../scripts/tests/test_ir1_loop_resources.py)从[独立的声明与嵌套输入](../../scripts/loan_kernel/differential_cases/nested-lexical-exits.dp)推导两条路径的析构次序。该证据覆盖固定样例的两条路径；从一般 Koven 源码导出 Rust 存储边界仍待验证。

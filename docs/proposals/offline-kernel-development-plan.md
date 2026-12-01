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

## P1 首片输入和交接

首片手写输入描述一个正常返回 `Unit` 的函数。局部编号等于声明次序，每个具名 Own 局部只属于函数根作用域。语句和终结点用同一输入源的半开字节区间定位。类型身份引用调用方交付的类型表。本片只接受按词法作用域清理的 MoveOnly 资源；纯内存 MoveOnly、Copyable 和未决能力各自保留身份，遇到使用这些类型的局部时报告范围外。当前适配层用手工事实模拟 Phase 2 交付。

图校验核对引用、区间、整值转移的类型和可达 CFG。结构通过的图才能进入所有权检查。对无环图按拓扑顺序合并“可能持有”和“一定持有”。转移的源要求在所有可达前驱上可用，目标要求在所有前驱上为空。未初始化或已移动源给出带原始访问区间的拒绝；覆盖已有资源是该图合同的错误。只有成功结果能向清理器交付原图和已经检查的操作。初始化程序点标识资源，后续转移只改变持有槽。

开工独立复审核对了 Guide 第 10、11 章和两套 Python 入口。清理器须单独验证同一出口上当前 owner 的逆声明序。Python 路径清理器的动作次序只用于展示，可用于对照路径、身份和次数。重复 Init 的 Python 反例需走清理核对入口。无环路径枚举只用于清理取证，超出预算须返回显式范围结果，不能交付部分计划。

## P1 离线实现与验收

独立 [Rust package](../../scripts/loan_kernel/rust/Cargo.toml) 只依赖标准库。根 workspace 的 `cargo metadata --no-deps` 仍列五个成员，试验 manifest 的同一命令只列试验 package。入口依次是 `graph::validate`、`ownership::analyze` 和 `cleanup::plan` / `cleanup::verify`。每一层只读上一层的成功产物。运行 `cargo test --locked --offline --manifest-path scripts/loan_kernel/rust/Cargo.toml` 可同时重放库测试和 Python 同图对照，宿主需要 `python3`。专用原型工作流已配置同一门禁。

- 同步调用限于已解析的直接函数、按位置传递的具名整值局部、正常返回 `Unit`。实参按源码顺序建立 Shared/Inout 或交付 Own，拒绝保留访问和冲突来源的字节区间。当前层的借用在这次调用返回时结束。
- 清理器在每条返回路径记录当前 owner 和最初的 `Init` 身份。候选漏掉空路径、错绑资源、遗漏、重复或逆序错误均可复现。遇到可达的 `Inout` 调用，所有权检查仍可通过；精确身份清理返回范围外，因为被调方可替换槽内资源。
- [同图对照](../../scripts/loan_kernel/rust/tests/replay.rs)把同一输入交给两套分析，再逐项检查手写预期。覆盖整值和分支、同步调用及冲突锚点、单一合流出口的清理身份，以及重复初始化在 Python 两个入口下的区别。复审发现的空源转移和同锚点诊断择序均已加入回归。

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

[出口一致性测试](../../scripts/loan_kernel/rust/tests/uniform_returns.rs)按返回块对小图的全量枚举计划分组，核对完整动作序列及分歧判定。含单臂消费资源的条件析构仍需逐路径取证。

## 一层 Shared 包装的被调方来源

Rust 的 `return_origin::check` 从 leaf 实际返回的稳定字段出发，核对该字段的实例化归属与结果类型，并对照 leaf 声明的来源形参。对 wrapper 的一或两个正常返回，按每个调用的实参位置映射这同一个字段。全部返回都符合各自的 `from` 声明时，才交付 wrapper 的来源证明。两个 Shared 实参可引用同一个 wrapper 形参。内核只读宿主交付的字段、借用形参身份和完整出口集。

[真实语料对照](../../scripts/loan_kernel/rust/tests/wrapper_origins.rs)验证了两个 L0162 的主、关联位置。错误 leaf 返回指向 `119..129` 的字段表达式及 `70..78` 的形参。错误 wrapper 分支指向 `291..311` 的转发调用及 `151..157` 的形参。两个含 caller 的例子共享同一份合法的被调方来源；caller 是否在借用存活时移动该来源，需另外核验。

[单文件 Phase 2 重放](../../scripts/loan_kernel/phase2_replay/tests/origins.rs)的基线为 `ebd4916e4b7ac43ea73509bc9c52b8b94afe7ef7`。检出该提交后运行 `cargo test --locked --offline --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml --test origins`。宿主读出声明的 `from`、实际返回的字段及其可变性，再用每个返回调用选中的形参与实参绑定构造内核输入。分支形态限于尾部布尔形参控制的提前返回和最终返回，使证明与诊断的形参下标可直接对回源码。具名实参可重排。额外语句、其他被调函数和前置或中置的条件形参超出此范围。

两份固定编译器都复现了上文两例 L0162 的主区间与关联区间。修正第二个分支后，两者与离线内核都接受。只将第一个分支改为具名实参并重排，两者与内核都将错误调用定位到 `310..330`，关联声明仍为 `151..157`。两份含 caller 的源码各自获得相同的被调方证明；编译器检查完整文件时，last-use 通过，live-source 在调用方的 `436..442` 报 L0135。

用 P0 两份固定 `kovenc` 重放以下命令，静态差分各 4/4。另将 [last-use 正例](../../scripts/loan_kernel/differential_cases/wrapper-origin-last-use.ko)复制至临时目录分别执行 `kovenc run wrapper-origin-last-use.ko`，两者均退出 2、stdout 为空，报 `native object UnsupportedSource: frontend lowering failed with UnsupportedNode`。此样例的原生输出和执行时来源仍是缺口。

```sh
python3 -m scripts.loan_kernel.ir1_wrapper_origins --compiler <kovenc>
```

### 一级字段重借的 Rust 首诊断

在提交 `4603f47d26655c64818857c8496dfa6942dd72f5` 运行 `cargo test --locked --offline --manifest-path scripts/loan_kernel/rust/Cargo.toml --test field_reborrow`。独立的 [field_reborrow 检查器](../../scripts/loan_kernel/rust/src/field_reborrow.rs)接收同一个活跃整值父借用、两个按位置传递的一级字段、字段声明可写性和形参模式。普通 class 身份、父权限在调用期间活跃及直接同步 Unit 调用由宿主证明。六项测试覆盖同字段与不同字段、读写顺序、首个错误、非法来源区间，以及同一字段在不同实例化类型中的身份。

固定较早主干 `bff0be0eef54f5d18b2581f1d2ee5301ee609570` 的编译器（SHA-256 `f581b8de85ea2625a665600a150e4b1ab44623ffb6b26b58dde0a1cdd9277b72`）与 #526 合入点 `387614cdd27b201846d351a65388621b8ff8ee3f` 的编译器（`4b90709355ec458a0170c1c067f02a3bad9cbd3e10136fabc13c0755707dbe52`）。用两份工件分别检查 64 份 `String` 字段源码，变化项为父借用模式、两个字段的可写性、两个形参各自的模式和第二个实参选中的字段。另以源码锚点向 Rust 检查器交付相应的声明与调用输入。每份编译器均有 21 例接受、37 例首报 L0134、6 例首报 L0135，首条错误码及主位置、来源、所选形参三个区间与 Rust 逐例一致。较早实参为 Inout 时，L0135 的来源只覆盖其 `&`；为 Shared 时覆盖完整字段表达式。

11 例在完整编译器中另有第二条 L0134。Rust 接口只交付首条拒绝。本片验收限于静态判定和来源位置；字段写入及条件析构的原生效果分别保留原有验证缺口。

### 从 Phase 2 源码快照取得字段重借输入

固定提交 `24a92099fae9e6b3f238a064ce116e0352e3d739` 后，运行 `cargo test --locked --offline --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml --test field_reborrow`。九项[定向测试](../../scripts/loan_kernel/phase2_replay/tests/field_reborrow.rs)在同一份已通过名称和基础类型检查的快照中解析父形参、普通 class、两个实参和所选形参。宿主用字段符号和声明名称区间定位主构造器中的 `val` 或 `var`，用已解析投影的类型处理具体泛型实例。隐式 `borrow`、交换读写次序、多字节前缀和字段改名均有回归。

四份原始源码各自产生完整输入，内核接受不同字段的读写；同字段冲突命中 L0135，只读父借用和只读字段命中 L0134。再把前述 64 份源码逐一交给宿主，得到的字段身份、可写性、形参和实参区间均与源码吻合，全部首条判定与位置复现两份固定编译器的结果。宿主仅检查所选 caller 中这一次调用的入参，目标函数取已解析签名。宿主读取的 Phase 2 产物和现有解析器均来自生产前端的只读 API。固定同一内核、宿主和语料，分别取较早主干 `bff0be0eef54f5d18b2581f1d2ee5301ee609570` 与 #538 合入点 `6504c641de949e6026f8f9a134457f040152a4e3` 的前端源码，在干净目录执行宿主全套测试，各通过 25 项，其中 9 项为本片。

### 更换编译器后重放 64 份字段重借源码

检出 `f10b52815eddb02c6d5d1379fb1048b4b76b111e`，从仓库根目录运行以下命令。

```sh
python3 -m scripts.loan_kernel.field_reborrow_matrix --compiler /path/to/kovenc
```

命令生成上节同一批源码，逐例核对 SHA-256，并把同一文件交给 Rust Phase 2 宿主和指定的编译器。仓库中的[冻结结果](../../scripts/loan_kernel/differential_cases/projected-reborrow-matrix.tsv)每行保存用例名、源码摘要、首码、主位置、来源、形参位置及额外错误数。报告包含实际工件哈希。发生差异时可以从 `failures` 定位具体权限组合和未匹配项。退出 0 表示所有项相符，1 表示观测与冻结结果不同，2 表示输入或工具未提供完整观测。

用上节两个已固定的 v1 工件分别实跑，均为 64/64；Rust 首条判定为 21 例接受、37 例 L0134、6 例 L0135。编译器各有 11 条额外错误，矩阵只核对其数量。原型 CI 使用 `--rust-only` 在 Ubuntu 实际重放 64 份源码并与冻结结果核对；报告仅在实际调用 v1 时提供编译器身份和额外错误计数。

### 具名字段重借的绑定与求值顺序

固定离线宿主和内核到 `f7d2fa466d291b228ee03b194b9964cb5ae16319`。宿主从 Phase 2 读取实参绑定的形参下标，内核在两个实参都通过结构验证后按源码顺序检查权限。重放[字段测试](../../scripts/loan_kernel/phase2_replay/tests/field_reborrow.rs)的命令为 `cargo test --locked --offline --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml --test field_reborrow`。固定宿主、语料和内核，分别换用前端 `bff0be0eef54f5d18b2581f1d2ee5301ee609570` 与 `7e499b3306a77a7e411b78d8a2bf39c1df4f8b6b`，两次宿主全套各通过 28 项，其中 12 项为字段重借。

在上节 64 份源码的 `visit(A, B)` 调用上分别替换为 `visit(seen = A, target = B)`、`visit(A, target = B)`、`visit(target = B, seen = A)`，形参声明保持原序。P0 表中两份编译器及上节较早主干的工件均重放了 64 份原始源码和 192 份变体。三个工件各自对每种写法均有 21 例接受、37 例首报 L0134、6 例首报 L0135。每例的首码及主位置、来源和所选形参位置与 Rust 宿主一致。每份编译器在 192 份变体中另报 33 条错误，内核只报告首条。原位置语料及冻结结果未变。

迁移时检出带具名重放入口的工具提交 `a1521618993f92133ec08ff66cac17efefdf902c`，从仓库根目录执行 `python3 -m scripts.loan_kernel.field_reborrow_matrix --named --compiler /path/to/kovenc`。入口先核对 64 份位置源码的冻结摘要，再用实参求值顺序对应的位置用例重定位主位置、来源与形参位置。倒序访问不同字段时同时交换对照中的字段可写性。额外错误数按用例核对。三份固定工件各自得到 192/192，额外错误各 33 条。原型 CI 使用同一入口的 `--named --rust-only` 检查首条判定及位置；编译器的额外错误数由带 `--compiler` 的运行提供。

在[不同字段的写入样例](../../scripts/loan_kernel/differential_cases/projected-reborrow-distinct-fields.ko)中，于 `relay(&h)` 返回后增加 `println(h.right)`。位置调用和倒序具名调用在三份编译器上均通过 `check`；六次 `run` 均退出 2，stdout 为空，报告 `frontend lowering failed with UnsupportedNode`。字段写回的原生输出及 #519 条件析构的原生缺口继续单独记录。

### 本地所有者字段借用的 Rust 重放

固定工具提交 `00097d2982afab6fb520616909f28ce5acb3560e`，从仓库根目录执行 `python3 -m scripts.loan_kernel.field_reborrow_matrix --owned --compiler /path/to/kovenc`。宿主读取无参 caller 的两条语句：用字面量实参构造一个普通 class，绑定到局部 `val` 或 `var`，随后立即把这个对象的两个一级字段传给同步 Unit 函数。局部声明、构造类型、实参根、字段和所选形参都取自同一份 Phase 2 快照。内核用同一套字段冲突规则处理本地根和已有父借用；后者还受父权限约束。

128 份位置及倒序具名源码分别产生 52 例接受、52 例 L0134 和 24 例 L0135。P0 两份工件及较早的 `bff0be0e` 工件与 Rust 对全部用例的首诊断、主位置、来源、所选形参和额外错误数逐例吻合。三个工件各报告 12 条额外错误；Rust 仅交付首条。另用 [#562](https://github.com/Halckon/Koven/pull/562) 的 Python 中立图对同一批源文件核对判定、主位置和冲突来源，结果一致。原有 64 和 192 份父借用源码仍各自单独计数。

固定上述工具，分别从 `bff0be0eef54f5d18b2581f1d2ee5301ee609570` 和 `2c84731f66147e5201668ac6975da8e7181c12aa` 取前端源码，干净构建并执行宿主全套测试，各通过 31 项。CI 的 `--owned --rust-only` 检查冻结对照与 Rust 的首条结果。[#562](https://github.com/Halckon/Koven/pull/562) 的独立原生程序另在调用方读取写回字段和兄弟字段。

### 在同一份源码上观察字段写回

检出工具提交 `8224f334ed86639a5b2d72d8d559e6ded80468f9`，从仓库根目录运行 `python3 -m scripts.loan_kernel.owned_field_native --compiler /path/to/kovenc`。每组八例覆盖 `val`／`var` 本地根、位置／倒序具名实参，以及读左写右／读右写左。Rust 宿主检查调用点；同一份源文件再由指定编译器执行 `check` 和 `run`。两组有序源码摘要和预期输出固定在[重放测试](../../scripts/tests/test_owned_field_native.py)。

普通对象在被调函数内打印读取字段、写入前的目标字段、写入后的目标字段和再次读取的兄弟字段。第二组对象在作用域退出时由 `deinit` 追加打印 `drop`、`this.left` 和 `this.right`。读左写右的末三行是 `drop / left / written`，反向则是 `drop / written / right`。三个固定工件各 16/16，原生退出 0、stderr 为空，所有输出逐字节吻合。退出时的字段值和析构次数取自实际运行；这 48 次原生运行使用本机固定工件，原型 CI 对这个入口运行单元测试。

这批源码只包含直线正常退出。在三个工件上另跑 #519 的原始 `cleanup-conditional-after-join.ko`，六次 `check`／`run` 都退出 2，仍报 `ownership analysis contains deferred codegen facts`。经 `inout` 父借用再写字段的原生缺口也继续单独记录。

## P2 扩展证据与迁移边界

三个扩展先用现有 Python 分析入口和固定编译器取证，保持与 Rust 切片的独立性。下列命令从仓库根目录运行，末尾均追加 `--compiler <kovenc 路径>`。使用的两份工件见 P0 首轮验证表。扩展用例单独计数。

| 切片 | 重放入口 | 可观察结果 |
|---|---|---|
| 一层具名包装的 Shared 来源 | `python3 -m scripts.loan_kernel.ir1_wrapper_origins` | 手写 leaf 函数体和包装函数各正常返回的实参绑定。正确转发允许移动无关实参、最后使用后移动来源。错 leaf 和错包装分支命中 L0162，提前移动来源命中 L0135。两份编译器各 4/4，三个负例核对主、关联区间。 |
| 循环词法资源 | `python3 -m scripts.tests.test_ir1_loop_resources` | 先用原 CFG 检查所有权，再展开给定路径，按初始化语句和当轮出现序号区分实例。带真实 `deinit` 的 0、1、2 轮共 15 行输出在两份编译器上与原生逐行相符。遗漏、重复、错轮、错 owner 均有反例。 |
| 普通字段的值用途 | `python3 -m scripts.loan_kernel.ir1_field_moves` | 普通非 Copyable 字段移出按 Guide v0.47 拒绝 L0132。复制字段保留整个 owner，消费整值后本函数的清理义务为零，此后再读字段命中 L0131。两份编译器各 4/4，两个拒绝均核对主位置和两个关联标签。析构义务在图上核验。 |

Rust 的 `field_values::check` 复用已解析的类型能力，按实例化 owner、字段和所选形参的声明身份检查单个已初始化参数的直线值用途。宿主只传入整值或一级投影，嵌套投影的识别留在宿主。两个声明即使同为 Copyable，其类型索引也须匹配。字段复制保留整个 owner，整值作为 Own 参数传递后记为已交付。此切片只报告这两种去向。四个真实样例中的 `Resource` 都没有声明 deinit，纯 MoveOnly 的具体 ASAP 清理位置需要另行分析。

[四份源码的 Rust 对照](../../scripts/loan_kernel/rust/tests/field_values.rs)直接引用已有语料，手工提供声明身份并核对源码字节。两份固定编译器各有两个接受和两个拒绝。L0132 的主区间、字段声明、所选形参分别为 `182..187`、`45..50`、`79..97`。L0131 的主区间、此前整值移动和当前形参分别为 `234..240`、`212..216`、`130..144`。基线迁移协议中的独立宿主另用真实 Phase 2 声明身份重放这四例。

在 Python 既有工作列表上计数，带词法资源的循环样例求值 3 个块，#518 的回边拒绝样例求值 7 次、合流状态增长 3 次。循环前串联 1、4、8 个菱形分别求值 6、15、27 次；这些图的最大工作队列均为 2。有限轨迹只证明对应运行。一般循环清理、跨 Unit 包装、生产阶段接入，以及提交生产 ADR 的准入条件留待后续阶段。

### 一层 Shared 包装的原生对照

以 [last-use 正例](../../scripts/loan_kernel/differential_cases/wrapper-origin-last-use.ko) 为输入，两份 P0 固定编译器都接受静态检查。原样运行均退出 2，stdout 为空，报 `frontend lowering failed with UnsupportedNode`。保留同样的 owner 构造、两次消费和字段打印，即使去掉借用返回函数、将 `println(view)` 改为直接读取字段，仍可观察到相同的工具错误。仅凭这条错误不能定位失败的 lowering 节点。

[原生重放入口](../../scripts/tests/test_ir1_wrapper_origins.py)在临时目录把 `consume` 的函数体从打印 `h.name` 改为打印固定的 `"taken"`。对照保留一层 wrapper、稳定字段、显式结果绑定，以及最后使用前后各一次整值交付。交换 wrapper 两个 caller 实参时，同时调整两次消费的 owner。两份固定编译器和离线判定分别重放两种顺序，四次原生运行均退出 0、stderr 为空，标准输出逐字节吻合。

| wrapper 实参 | 使用前、后消费的 owner | 原生输出顺序 |
|---|---|---|
| `source, other` | `other`、`source` | taken → borrowed → taken |
| `other, source` | `source`、`other` | taken → other → taken |

从仓库根目录运行 `python3 -m scripts.tests.test_ir1_wrapper_origins --compiler <kovenc>`。这两次成功取证单独计数。原样例的工具错误继续保留；这里的运行结果只覆盖使用固定标记的消费函数。

本轮本地验收在 macOS arm64 上通过 Rust 25 项单元测试、5 项宿主集成测试、rustfmt 和全 target Clippy。专用工作流列出的 Python 39 组测试在 3.9.6 和 3.12.13 上各通过 360 项，均无跳过。以上为本地结果。

## Rust 回边上的整值可用性

`ownership::check_flow(Input)` 复用结构与类型能力校验，在允许回边的 CFG 上检查整值操作和直接同步调用。工作列表区分尚不可达的块与入口的全空状态。前驱状态在槽上有分歧时记为“可能持有”，直到所有可达入口稳定后，再检查覆盖、不可用访问及借用冲突。没有可达 Return 的循环也检查其可达操作。成功结果只证明本档位的可用性，循环析构仍需动态资源身份证据。现有 `graph::validate → ownership::analyze → Checked` 继续要求无环，只有这条入口能交给 Rust 清理器。

从 `scripts/loan_kernel/differential_cases/` 对下列文件运行 `<kovenc> --message-format=json check <文件名>`。用 P0 的两份固定二进制分别重放，二者结果相同。Rust/Python 测试各自检查同一份手写控制流，借用源码位置只用于诊断锚点。档位限于具名词法资源、整值消费和同步 Unit 调用；fresh 样例的循环局部仅抽取每次初始化和同轮消费。

| 输入 | Rust 与 Python 可用性 | 固定编译器的实际结果 |
|---|---|---|
| `flow-loop-fresh.ko`，每轮创建新资源并消费 | 接受 | `check` 退出 0。 |
| `flow-loop-consumed.ko`，消费外层槽后回到循环头 | 拒绝。首条诊断位于体内参数 `221..226` | 退出 1。两条 L0131 的主区间为 `221..226` 和出口的 `246..251`。Rust 对外返回首条拒绝。 |
| `flow-loop-restored.ko`，消费后重新初始化外层槽 | 接受 | 退出 2，报告 `ownership analysis contains deferred codegen facts`。保留为工具错误，v1 接受性未验收。 |

独立复审用三槽具体占用状态逐步探索 120,000 张小图，覆盖 84,044 张含可达环的图及 35,956 张 DAG。合法、错图、拒绝与冲突位置均与 Rust 判定一致。上述三份源码仅验证静态 `check`；0/1/2 轮的原生析构轨迹属于单独的 P2 循环实验。

## 有限循环轨迹的动态资源身份

`cleanup::trace::replay` 先验证整个 CFG 的所有权，再核对选定的有限入口至 Return 块序列。每个实例以初始化块、语句序号和该处在轨迹上第几次执行标识。Transfer 保留实例并更新持有槽；Move 和 Own 记录对外交付，Own 还保留实参序号。返回处为仍持有的实例按 owner 逆声明序记录本地清理义务。`trace::verify` 核对候选事件的次数、实例、持有槽、轨迹步、语句、实参和顺序。所经 Inout 的替换效果继续单独报告范围外。

[原生样例](../../scripts/loan_kernel/differential_cases/loop-resource-handoffs.ko)每轮构造一个带编号资源，转移后交给 Own 参数；另一个编号 0 的资源留在调用方。已知的 sink 打印接收编号，资源析构打印释放编号，调用方恢复执行后打印 back。按 0、1、2 轮运行时，两份固定编译器各自以状态 0 结束，24 行标准输出逐字节相同。每轮交付的实例在 back 之前析构，调用方持有的资源在 exit 之后析构。这项析构时机证据属于该 sink 的实际执行。一般循环体内词法局部的本地析构仍依赖显式存储寿命建模。

从独立 Rust package 目录运行下列命令，可重放同一组轨迹并与已冻结的原生观测逐字节比较。重新采集时，将样例复制至临时目录，用对应完整提交和二进制 SHA-256 已核实的 `kovenc run loop-resource-handoffs.ko` 获取标准输出。

```sh
cargo run --quiet --locked --offline --example trace_handoffs |
  diff -u ../differential_cases/loop-resource-handoffs.stdout -
```

[故障测试](../../scripts/loan_kernel/rust/tests/finite_trace.rs)覆盖跨轮转移、错轮身份、错 owner、遗漏、重复、同次调用的多个 Own 实参和空路径错误优先级。独立解释器另核对了 511 条分支轨迹和 8,705 个动态实例。指定轨迹的结论只覆盖本次执行路径。

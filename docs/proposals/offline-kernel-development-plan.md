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

当前有两个独立的私有 Cargo 工作区。Python 包继续提供参考演算、图模型和差分入口。各实现的判定分别保留，便于轮换 v1 时定位差异。

- [Rust 内核](../../crates/lang-frontend-kernel/Cargo.toml)只用标准库。`input` 定义中立输入，`graph` 校验结构，`ownership` 检查可用性。无环路径上的 `cleanup` 消费检查成功的产物。字段、接收者和返回来源查询各有自己的输入范围。
- [Phase 2 重放宿主](../../scripts/loan_kernel/phase2_replay/Cargo.toml)通过两条本地测试依赖连接内核和 `lang-frontend`。解析后的声明、类型和源码区间在宿主转换。轮换前端时先固定宿主提交，按下节协议分别重放。
- [生产工作区检查](../../scripts/check_workspace_dependencies.py)维护生产成员与直接依赖。主干 `49e25944c69eb7d45bcb65ceed0fb44df5f1c3a6` 有六个成员，其中的 `lang-cli-kernel` 属于 CLI。两个离线包都不在其中。

从仓库根运行 `python3 -B scripts/loan_kernel/rust/tests/workspace_boundaries.py` 可单独核对离线边界。现有 Offline Rust Kernel 作业也执行一次。检查通过 `cargo metadata --locked --offline --no-deps` 核对两个私有工作区各自只有一个成员、内核无包依赖、宿主仅有上述两条无条件本地 dev 依赖。它只检查直接声明。源码行为、传递依赖和锁文件更新另行验证。源码基线仍用 Git 提交标识。

后续拆 crate 的条件是出现第二个真实消费者、依赖与编译成本需要隔离，或需要独立发布的稳定数据合同。每一次拆分都要验证依赖方向和接口收益。J30 后由正式架构决策确定生产 crate 放置与 workspace 成员。

## 基线及迁移协议

**用完整 Git commit 固定基线。** 从 `7c90d95cd58c89404e4cf23fe7753bf3974709dd` 建一个干净的 detached worktree，得到同一份原型、语料、预期和相对路径。tag 可以作为查找用的别名，证据记录写其解引用后的完整提交 SHA。重放命令和档位沿用 [#518 基线](https://github.com/Halckon/Koven/pull/518) 已验口径。

对照编译器单独记录源码 commit、二进制 SHA-256 和必要的宿主/工具链。现有差分报告会记录哈希；比较其他已核实的编译器时，用可选 `--compiler-revision <完整 SHA>` 填入来源提交。参考演算修订和报告格式保持独立。编译器构建来源由构建记录核实。P0 首轮的两份 macOS arm64 工件及各自的 `build.json` 保存在主 checkout 的 Git 忽略目录 `.local-artifacts/offline-kernel/sha256/<sha256>/`，重放依赖对应 LLVM 运行环境。

v1 推进时，先在同一套图、语料和预期上重放旧、新两份编译器，记录接受、拒绝、诊断位置或工具失败的变化。随后把需要更新的语料和预期另提交，保留旧 SHA 供历史重放。两次构建间若没有编译器源码和依赖变化，结果用于验证对照工件轮换；编译器行为变化后的兼容性另验。

### 用 v1 的类型事实重放字段切片

完整重放基线为 `78e557317bcae66b1f0161db97cd77f4be676d39`。检出该提交，在仓库根目录运行 `cargo test --locked --offline --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml`。独立[测试宿主](../../scripts/loan_kernel/phase2_replay/tests/fields.rs)从单文件源码建立通过名称与类型检查的快照，读取指定顶层函数里的直线调用。宿主根据变量绑定确认是同一 Own 根，用实例化字段和所选形参的身份、类型能力及原始字节区间构造输入，再调用 `field_values::check`。超出覆盖范围的语句或有诊断的输入使该次重放失败。内核和生产前端分别位于该宿主的本地测试依赖中；在该固定提交上，根 workspace 有五个成员，离线内核只需标准库。

首次取证使用主干 `52d69cccdedefe475bf47aee52cb3648d342b91f` 的前端。四份既有源码都通过 Phase 2。内核得到两例接受、两例拒绝，两份 P0 固定编译器的静态诊断与下文字段表一致。将 `first` 改名为 `payload`，再在读取前加入中文注释后，L0132 主区间随源码变为 `192..199`，字段声明和形参变为 `45..52`、`81..99`。交换泛型类型实参，使同一字段实例化为 Int 时，内核和两个编译器都接受。

上述固定提交覆盖一个已初始化的 MoveOnly 根、一级普通字段和单个 Own 实参。它验证正常调用路径上的复制与交付。原生析构时机、跨 Unit 和生产阶段交接继续按各自的验收记录推进。轮换 v1 时先用 Git 核对两次检出中的宿主、内核和四份语料是否相同，再运行同一命令。记录有变化的输入，保留 P0 的编译器差分作为独立对照。专用原型 CI 随离线切片变更运行。仅前端源码或 manifest 变更时，由 v1 基线轮换在目标提交重放，或使用专用工作流的手动入口。

当前单文件的字段交付与字段重借共用声明表校验。同一实例化类型中，一个字段声明只占一个下标，重复访问复用该下标。否则同一字段可能同时被登记为可复制和只能移动。不同实例化可以共享完整的声明区间并得到不同类型，重借还要求声明的可写性一致。区间部分重叠或身份重复时，整个查询返回 `Invalid`，即使错误表项尚未使用。可在[输入回归](../../crates/lang-frontend-kernel/tests/field_inputs.rs)中复验。这个检查约束宿主交付的中立输入。

后续字段宿主沿同一根读取非空直接调用中的各个显式 Own 实参，按源码顺序提交用途，按已解析的形参下标取得实例化类型和声明区间。`both(value = h.n, all = h)` 先复制 Int 字段，再移交整值；交换为 `both(all = h, value = h.n)` 时，字段读取命中 L0131，两个关联区间分别指向先前交付的 `h` 和 `value` 形参。任一实参超出范围就不能提交该调用的投影。运行 `cargo test --locked --offline --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml --test fields field_cases` 可复验混合及逆序具名调用、同类型泛型形参、L0132 与范围外实参。

另用 `Holder(val n: Int, val m: Int)` 作原生对照。两参版按 `one, whole` 声明，三参版按 `one, whole, two` 声明，分别传入 `h.n`、`h` 和 `h.m`。每版再倒转形参声明顺序，对两种声明各测试位置调用与所有全具名排列，共 20 个程序。四份固定 v1 编译器每份接受 7 例、拒绝 13 例。宿主报告的首个拒绝均与 v1 的 L0131 及三个字节区间一致。接受例均用 `Holder(17, 29)` 实际运行，28 次执行都退出 0，二参版输出一行 `17`，三参版依次输出 `17`、`29`，stderr 为空。这个对照验证传入值和求值次序，析构时机另行验证。

### 字段交付失败后继续检查

同一份直线输入可用 `field_values::check` 取首错或成功状态，也可用 `field_values::diagnostics` 顺序读取全部拒绝。两者先核对整份输入，后面的无效引用或范围外参数会使查询整体失败。尝试单独移出 MoveOnly 字段时，L0132 的主区间指向本次访问的字段名，起因指向字段声明，根仍可交付。首次成功交付整值后，重复交付和读取任一字段都报 L0131，起因始终指向首次交付。每条诊断还保留本次所选形参的声明区间。范围仍限一个已初始化的根和一级普通字段，不推断分支合流或析构。

用上面的 `field_cases` 命令重放两份[源码回归](../../scripts/loan_kernel/phase2_replay/tests/field_cases/mod.rs)，分别核对同一次调用内拒绝后继续交付、移交后逆序具名读取。中立输入及首错兼容性用 `cargo test --locked --offline --manifest-path scripts/loan_kernel/rust/Cargo.toml --test field_inputs` 验证。

轮换时运行 `bash scripts/loan_kernel/replay_phase2_baseline.sh <含对照测试的宿主提交> <前端提交>`。上述两份拒例和三种先复制再交付的写法会自动与所选前端对照。测试先用手写预期核对离线结果，再为同一源码[独立运行基础所有权检查](../../scripts/loan_kernel/phase2_replay/tests/baseline/mod.rs)。拒例逐项比较诊断数量、次序、严重级别、错误码、主位置以及两个标签的角色和位置，正例还要求前端能交付完整的所有权结果。对照只用于整份文件的预期均已知的样例。前端所有权结果不参与投影，固定编译器的命令行对照仍单独记录。

另从[移交后读取样例](../../scripts/loan_kernel/differential_cases/field-move-read-after-consume.ko)派生 15 例。保留声明，给 `fail` 前增加 `fun part(own item: Resource): Unit {}`，按下表替换函数体。每个字母代表一行调用，多参函数在 `fail` 前按需声明，均取 Own、返回 Unit，类型取对应实参的实例类型。

| 调用记号 | 函数体序列 |
|---|---|
| T 为 `take(pair)`，P 为 `part(pair.first)`，N 为 `number(pair.second)` | TP、PPT、PTN、TTNT、TPN、TN、NNT |
| `both(whole, field)` 的 A 为 `both(pair, pair.first)`，B 和 C 分别按 field 在前和 whole 在前具名传入 | A、B、C、BN |
| `mix(field, copy)` 的 D 为 `mix(pair.first, pair.second)`，E 为 copy 在前的具名调用 | TD、TE |
| F 为 `send(pair.first, pair.first, pair)`，形参为 a、b、whole。G 为 `twice(pair, pair, pair.second)`，形参为 a、b、copy | FN、G |

合计 17 份源码，固定 `728508a6a9945587526865b741e373752c982a1c` 和 `b71aa5d43a89d1202d57a493e9607b90e40838fa` 各做一次逐文件静态检查。每版接受 1 份、拒绝 16 份，21 条 L0131 和 8 条 L0132 的顺序、主区间、起因和形参字节区间逐条一致，拒绝例的首错也一致。两版均接受 NNT，离线 `check` 返回预期的 `Transferred`。另重放上文 20 份 Holder 输入，17 条 L0131 与旧记录的顺序和按原生成规则重建的区间一致。这组沿用历史编译器证据。本轮未重跑原生执行。

### 入口重放的标准声明

`scoped_print_witness --from-main` 装载[所选前端基线的标准 Result 声明](../../crates/lang-std/koven/core/result.ko)。[入口宿主](../../scripts/loan_kernel/phase2_replay/tests/host/entry.rs)仅授权该标准源的 `SourceId`，按用户 `SourceId` 取回语法树，并用传入文件路径校验包名。手动指定 Boolean 序列仍使用单用户文件快照。

三份固定编译器各运行八组入口程序。五组能生成见证，覆盖标准 Result helper、返回 `Result<Int,String>` 的普通重载、同名函数、同名局部和带包的源码，15 对原程序与见证的 stdout、stderr、退出码逐一相同。另两组分别在宿主和编译器上报告 L0150（用户同名类型）与 L0146（包路径不匹配）。最后一组同时声明零参 Unit 入口和返回 `Result<Unit,String>` 的 argv 重载，固定编译器都运行零参入口，宿主明确报告超出 Unit 入口范围。标准 Display 候选及 Result 退出行为仍待独立验收。

固定宿主提交为 `9b38f861f38db9bf9fde0d9d6082b69649231a08`。同一宿主与前端 `bff0be0eef54f5d18b2581f1d2ee5301ee609570`、`b8fd9bcd5157ac9d7091819ff96159434fa155bb` 分别重放，各通过 9 项字段和 26 项源码清理测试，零跳过。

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

P0 复审确认历史重放须固定独立图源码，轮换时报告须记录实际编译器身份，严格重放须保留二进制工件。本轮用 Git commit 固定源码，用构建记录关联工件。Rust 试验的成功图产物、清理语义和 workspace 隔离见下文 P1 记录。生产准入随 J30 独立评审。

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

在主干合入点 `9ffb63d766cabfa755d38098b565d8d33eedc2f5`（#600）用上述 macOS arm64 工具链执行相同的离线构建，所得 `kovenc` 的 SHA-256 为 `2fba83894d6ccc6e05f27bf53cd61ca8ddab5289176470ab3df0c1e2ff030c33`。固定差分入口 `bdd9c69cafda659ea5b5f00ededc283bc9b7c937` 的 10 个用例均完成三方比较，其中 5 例接受、5 例拒绝，5 个拒例的规则与诊断行均匹配。

另以 `cf2dcb55e4de04e5719f249bb92e823dcf687c4d` 的 [#519 原件](../../scripts/loan_kernel/differential_cases/cleanup-conditional-after-join.ko)核对条件析构。保持调用与构造不变，分别选择省略假臂、显式空假臂或含 `println("retain arm")` 的假臂，并分别选择隐式结束或在共同出口的 `println("join")` 后加 `return`。显式空假臂配合显式返回时，原生输出 9 行、71 字节；打印假臂配合显式返回时输出 10 行、82 字节。两者的 `check` 与 `run` 都退出 0，输出符合各自的逐字节预期。其余四种写法（含原件）两条命令都以 `ownership analysis contains deferred codegen facts` 退出 2，stdout 为空。这六例单独记录。

在主干 `11b3ad55735f4a035f8c774b430da1817f5c3501`（#631）按 #600 的参数从干净归档构建，工件 SHA-256 为 `e4cfb048c4d8e2208b58e53b9b5614cf9183ece7a90be0bd86a082e83cd68262`。用同一 `bdd9c69c` 入口重跑两份工件，分别传入完整的 `--compiler-revision`。核对 #518 的十对输入、参考模型和图源码后，两份报告仅编译器提交与工件哈希不同。三方均为五例接受、五例拒绝，拒例诊断匹配 5/5。

上述六种条件析构写法在两份工件上重跑结果一致。显式假臂和显式返回同时存在的两个对照通过，输出逐字节匹配。其余四例（含 #519 原件）的 `check` 与 `run` 仍因待补全的 codegen facts 退出 2。

### 共享借用与移动冲突的原因重放

运行 `python3 -B -m scripts.loan_kernel.ir1_shared_conflict_replay --compiler <kovenc路径>`。重放前用 Git 对照 #518 合入点 `7c90d95cd58c89404e4cf23fe7753bf3974709dd` 的两对原件，报告中的 SHA-256 标识实际输入。选择将同一局部作为 Shared、Own 实参的两个 L0135 拒例，第一实参分别为整值和单层字段。每例保留原样并另测在逗号后换行的写法。换行后移动在第 9 行，起借仍在第 8 行，消费形参声明在第 3 行。

v1 的主区间指向移动实参，两个不同角色的标签分别定位最初借用的表达式和选中的 `own second: Resource` 声明。K1 只给出移动行、起借行和 shared 权限。从 `.lk` 独立构建的 Python 图以 LoanBegin 和 Move 提供根、字段投影及字节区间。四组比较单独计数，#518 的历史分母继续为判定 10 例、拒例诊断 5 例。

在主干 `0f4f642ac8ec702af4e371ea91a38713b6ba46c7`（#593，工件 SHA-256 `a86cee1e51abd66b236246e542d05ec11c7767fb81196e73a563bb052e577b81`）与上节 #600 的固定编译器上分别得到 4/4。对原样输出分别移除形参标签、互换标签角色、重复起借标签，或将 K1 消息改为第 1 行的 exclusive 借用。两份工件、两个案例共 16 次变异，历史诊断项均匹配，新增原因检查均报告差异。

### 在同一宿主上轮换 v1 前端

运行 `scripts/loan_kernel/replay_phase2_baseline.sh <宿主修订> <v1前端修订>`。两个参数接受本地 Git 可解析的提交或 tag，命令打印各自的完整提交 SHA。第一次选择已验证的宿主，之后只改第二个参数即可比较前端版本。

```sh
scripts/loan_kernel/replay_phase2_baseline.sh 9249982455295acf00637b71cd2946fe56c008ac bff0be0eef54f5d18b2581f1d2ee5301ee609570
```

宿主提交提供整个 `scripts/loan_kernel/`（含独立 Cargo 锁文件）及树外的 `partial-move.ko` 字段语料。默认其余文件来自前端提交，包含根 Cargo 配置、Rust 工具链声明和编译时引用的标准库。命令在临时目录运行宿主的 `cargo test --locked --offline`，需要本机已有相应工具链和依赖。依赖或源码接口不兼容时，保留 Cargo 的失败状态。完整编译器的诊断与原生执行由各自的固定工件另行重放。 [轮换命令](../../scripts/loan_kernel/replay_phase2_baseline.sh)

需要同时重放[字段重借完整诊断](#两个字段实参的后续诊断)时，选择含 `--frontend` 的宿主提交，在两个修订后追加 `--field-reborrow`。宿主测试通过后，脚本在同一归档和 Cargo 构建目录内用 Python 3 运行矩阵。该模式排除前端的 `scripts/__init__.py`，确保宿主提供 Python 模块。旧宿主仍可用原来的两个参数重放。

固定示例中的宿主，历史前端 `bff0be0eef54f5d18b2581f1d2ee5301ee609570` 和 #533 合入点 `2ff17b9e2c3dcf15f3ff0430eb044db180f8db14` 各通过 25 项。另取仅含字段测试的宿主 `c99b2143e6c6f818998e55e9fdc2400531872d15`，搭配自带三个测试入口的前端修订 `ae8453ba57f8523d1551524a8516118db8c847de`，Cargo 只发现预期的 `fields.rs`，9 项通过。

固定主干宿主 `e6a3434229eec67324360694acf44fbd56906c6a`，用同一命令分别载入较早前端 `bff0be0eef54f5d18b2581f1d2ee5301ee609570` 和 #600 合入点 `9ffb63d766cabfa755d38098b565d8d33eedc2f5`。两次使用的 `crates/lang-frontend/src/` 源码树不同，均通过全部 74 项 Phase 2 宿主测试，零跳过。

## P1 首片输入和交接

首片手写输入描述一个正常返回 `Unit` 的函数。局部编号等于声明次序，每个具名 Own 局部只属于函数根作用域。语句和终结点用同一输入源的半开字节区间定位。类型身份引用调用方交付的类型表。本片只接受按词法作用域清理的 MoveOnly 资源；纯内存 MoveOnly、Copyable 和未决能力各自保留身份，遇到使用这些类型的局部时报告范围外。当前适配层用手工事实模拟 Phase 2 交付。

一次同步二元 `Op::CallSharedFieldOwn` 调用有一个 Shared 字段和一个 Own 整根。宿主按源码求值顺序排列操作数和对应形参。同一声明在不同调用点若对应不同序列，应分别建项。结构校验按模式识别字段，核对所属名义类型和字段类型。字段限于一级 `Copyable`。不可达块仍须满足声明引用与区间约束。

若两项访问同一个可用根，先借后移在交付处报借用冲突，先移后借在完整字段表达式处报根不可用。不同根成功调用后，清理保留字段所属根，对需要词法清理的交付根，按 Own 实参的实际位置（0 或 1）记录交付。后续再次移动已交付根时，来源查询也按模式查找消费点。此处验证中立图。源码宿主能构造哪些调用另见下方的 Phase 2 对照。 [中立图回归](../../scripts/loan_kernel/rust/tests/shared_field_own.rs)

中立图分别核对正常返回、两根都需要条件标志的合流、重复借用同一字段的回边，以及每轮重开的词法槽。被交付的槽关闭时不再析构。同根借用冲突和回边重复移交在生成轨迹前拒绝。纯移动根可以参与轨迹查询，其交付不会产生词法资源事件。无环标志计划把仍持有的纯移动根另列为[立即释放](#纯移动槽的立即释放)，其余返回清理计划仍只接受词法资源槽。带回边的 `flow_flags` 按类型无关的同一汇总分列，但没有单独测试含字段调用的回边图。运行 `cargo test --offline --locked --manifest-path scripts/loan_kernel/rust/Cargo.toml --test shared_field_own`。

原生独立对照给 `Resource(val id: Int)` 增加按编号打印的析构，调用空体 `inspect(borrow first: Int, own second: Resource)`。#600、#631 对 10 个原件及其中 5 个去掉析构的等字节长度对照各执行 `check` 和 `run`，两版结果一致。借用 1 的字段并交付 2 后，先析构 2，调用方用完返回的 1 后再析构 1。若返回前用 3 覆盖 1，依次析构 2、1、3。若将 1 移入已空的槽再返回，仍只析构 2、1。同根冲突报 L0135，返回或再次交付已移走的根报 L0131。条件调用的四种组合（返回原根或 Unit，各配省略或显式空假臂）均因 deferred codegen facts 退出 2。上述按编号分支打印的析构体超出字段源码投影范围，这些运行只作原生对照。

[字段源码回归](../../scripts/loan_kernel/phase2_replay/tests/whole_calls/fields.rs)从 Phase 2 的名义类型和资源能力生成根类型表。不保留打印位置的入口中，单个不可变 `Int` 字段的普通类可以没有成员，也可以只有一个空 `deinit`。后者须核对已解析的析构声明和体身份。两根都需要词法清理时，可直接重放交付、覆盖、返回值移出和剩余析构。回填已移空的第二根并返回第一根时，出口只清理新实例。覆盖第一根时先析构旧实例，返回值移出后出口为空。混合根也可检查可用性并重放轨迹，只有词法资源产生事件。同一投影的无环标志计划把回填后仍持有的纯移动根列为出口立即释放，把覆盖仍持有的纯移动根列为赋值前立即释放；交换两类根后，词法释放与轨迹的覆盖和出口事件一致。整值调用入口保持原范围。运行 `cargo test --locked --offline --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml --test whole_calls fields::lexical`。

[单臂字段调用](../../scripts/loan_kernel/phase2_replay/tests/whole_calls/guarded.rs)允许调用方只有一个 Boolean 形参，并把唯一一次字段调用放进省略 else 的 `if (flag) { ... }`。宿主核对条件就是该形参、臂内只有一次字段调用且有花括号，投影为条件入口、调用臂和共同返回三块。显式 else、臂内多余语句、字面量条件、非 Boolean 形参、无条件调用和整值调用均不投影。词法第二根只在跳过调用的路径上于出口析构，标志在构造时置位、交付时清除；纯移动第二根共用该标志并列为出口立即释放。臂内同根借用与交付报 L0135，返回一条路径已交付的根报 L0131。上文条件调用的原件均因 deferred codegen facts 退出 2，本切片没有原生对照。运行 `cargo test --locked --offline --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml --test whole_calls guarded`。

重复字段调用另用离线轨迹核对同一槽先后交付的两个实例。#600、#631 的原生对照不含该例，分别对其余八份输入执行原件 `check`，另在末尾添加 `fun main(): Unit { val result = transfer() }` 执行 `run`。同根冲突均报 L0135，主区间 `223..231`、共享字段 `210..221`、形参 `76..96` 与投影一致。其余七份均通过，包括宿主排除的整根借用和打印析构。打印例输出两行 `drop`，其余六份没有输出。离线轨迹核对当前函数的交付、移出和本地析构义务。原生输出无法观测空析构的次数和顺序。

[保留打印位置的字段投影](../../scripts/loan_kernel/phase2_replay/tests/whole_calls/fields/prints.rs)另接受仅调用一次标准 `println`、实参为纯字符串字面量的析构体。两个宿主共用已解析调用检查。按槽保留字面量的源码区间，转义仍保留原始拼写。旧入口继续拒绝有打印的析构体。

固定样例的空 `inspect` 接收右根，`main` 在得到返回值后打印 `returned`。原件依次输出 `right returned left`（每项一行）。覆盖左根时，标记前多一行 `left`。回填已移交的右根时，标记前多一行 `right`。两次新增打印分别对应当前函数的覆盖和正常离域。原生对照只核对接收方和入口的打印相对于 `returned` 标记的顺序。相同打印文本无法区分动态实例，回归另查构造点。#600、#631 对这三份、含转义的对照及四个范围反例分别执行 `check` 和 `run`，均成功，两版输出逐字节一致。用户同名函数、插值、多条打印及带打印资源的整根借用均超出本入口范围。

图校验核对引用、区间、整值转移的类型和可达 CFG。结构通过的图才能进入所有权检查。对无环图按拓扑顺序合并“可能持有”和“一定持有”。转移的源要求在所有可达前驱上可用，目标要求在所有前驱上为空。未初始化或已移动源给出带原始访问区间的拒绝；覆盖已有资源是该图合同的错误。只有成功结果能向清理器交付原图和已经检查的操作。初始化程序点标识资源，后续转移只改变持有槽。

开工独立复审核对了 Guide 第 10、11 章和两套 Python 入口。清理器须单独验证同一出口上当前 owner 的逆声明序。Python 路径清理器的动作次序只用于展示，可用于对照路径、身份和次数。重复 Init 的 Python 反例需走清理核对入口。无环路径枚举只用于清理取证，超出预算须返回显式范围结果，不能交付部分计划。

## P1 离线实现与验收

独立 [Rust package](../../crates/lang-frontend-kernel/Cargo.toml) 只依赖标准库。首轮验收时，根 workspace 的 `cargo metadata --no-deps` 列五个成员，试验 manifest 的同一命令只列试验 package。当前边界见[模块与 crate 边界](#模块与-crate-边界)。入口依次是 `graph::validate`、`ownership::analyze` 和 `cleanup::plan` / `cleanup::verify`。每一层只读上一层的成功产物。运行 `cargo test --locked --offline --manifest-path scripts/loan_kernel/rust/Cargo.toml` 可同时重放库测试和 Python 同图对照，宿主需要 `python3`。专用原型工作流已配置同一门禁。

- `Op::CallUnit` 限于已解析的直接函数、按位置传递的具名整值局部、正常返回 `Unit`。一级共享字段另由上节的 `Op::CallSharedFieldOwn` 表示。实参按源码顺序建立 Shared/Inout 或交付 Own，拒绝保留访问和冲突来源的字节区间。当前层的借用在这次调用返回时结束。
- 清理器在每条返回路径记录当前 owner 和最初的 `Init` 身份。候选漏掉空路径、错绑资源、遗漏、重复或逆序错误均可复现。遇到可达的 `Inout` 调用，所有权检查仍可通过；精确身份清理返回范围外，因为被调方可替换槽内资源。
- [同图对照](../../scripts/loan_kernel/rust/tests/replay.rs)把同一输入交给两套分析，再逐项检查手写预期。覆盖整值和分支、同步调用及冲突锚点、单一合流出口的清理身份，以及重复初始化在 Python 两个入口下的区别。复审发现的空源转移和同锚点诊断择序均已加入回归。

### 从本地持有的普通 class 借用可写字段

离线 IR1 接受由具名 Own 根及已解析的一级普通 class 字段组成的独占 Place。局部绑定可以是 `val` 或 `var`，写权限取决于所选字段的声明。按求值顺序建立的共享和独占借用可同时访问不同字段；同字段或整值与字段重叠时，后一次访问与先前借用冲突。临时、缺少字段声明、嵌套投影和 Reserved 投影仍在此切片之外。[图级回归](../../scripts/tests/test_ir1_reborrow.py)

本轮取本节上方基线表中的三个编译器工件，分别检查同一批 128 个源码与手工中立图。变化项为根绑定、两个字段各自的可写性、两个形参各自的模式、是否同字段，以及位置调用或倒序具名调用。三份工件逐例与图的首判定相符，均有 52 例接受、52 例首报 L0134、24 例首报 L0135。拒绝均核对主位置，冲突另核对先前实参的来源位置。

从仓库根目录执行 `python3 -m scripts.tests.test_ir1_reborrow --compiler /path/to/kovenc`。[原生对照](../../scripts/loan_kernel/differential_cases/owned-field-writeback.ko)在两个本地对象上分别按位置和倒序具名传递参数。三个工件均静态接受并原生退出 0，stderr 为空。两次调用依次输出 `left-one / left-one / new` 与 `left-two / left-two / new`（每项一行），分别观测到 callee 的读值、caller 保留的兄弟字段和写回的字段。经已有 `inout held` 再转借 `&held.right` 的对照在三个工件上仍于 lowering 退出 2，原生写回继续留待验证。

### 方法接收者在实参求值期间的借用

[Rust 接收者检查](../../crates/lang-frontend-kernel/src/receiver.rs)验证一次已解析的同步 `inout` 方法调用。宿主提供已初始化的整值 Own 根、接收者和实参的根身份，以及实参求值与调用激活的源码位置。入口假定涉及的根没有既有活跃借用，实参只产生一个效果。嵌套调用正常返回时结束的共享借用允许激活；交给外层方法的共享借用持续至该方法返回。同一根在预留期间被移动时立即产生冲突。此查询的成功结果只覆盖本次调用的借用关系。

两份 P0 固定编译器分别运行三个现有 `.ko` 样例。结果与 [Rust 源码锚点测试](../../scripts/loan_kernel/rust/tests/receiver.rs)和 [Python 中立图](../../scripts/loan_kernel/ir1_receiver_calls.py)一致。

| 方法调用 | 实测结果 |
|---|---|
| `worker.update(worker.read())` | 内层读取先返回，随后激活接收者，静态检查接受。 |
| `worker.link(worker)` | 激活时仍持有同根共享借用。L0135 主区间为 `296..302`，接收者区间为 `284..290`。 |
| `worker.update(consume(worker))` | 实参求值时移动已预留的根。L0135 主区间为 `306..312`，接收者区间为 `284..290`。 |

重放命令为 `cargo test --locked --offline --manifest-path scripts/loan_kernel/rust/Cargo.toml --test receiver` 和 `python3 -m scripts.loan_kernel.ir1_receiver_calls --compiler <固定 kovenc>`。这两条命令用手工给定的效果与字节位置校验同根调用。

[Phase 2 宿主](../../scripts/loan_kernel/phase2_replay/tests/receiver_input/mod.rs)从零参调用者的局部声明、普通类构造、已选中的方法或函数以及实参交付模式恢复两阶段接收者输入。根按局部符号区分，所选方法体决定内层只读调用能否在激活前结束。切片只接受单 Int 存储字段、无析构的直接构造、已知无额外副作用的调用，以及调用后立即按值返回一个具名根。运行 `cargo test --locked --offline --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml --test receiver` 可核对两个冲突区间和内外调用的右括号；注释里的括号及多字节文本也在[回归](../../scripts/loan_kernel/phase2_replay/tests/receiver.rs)中。

从上述三份源码分别选择同根或异根实参，并重放原名及改名加中文注释两种写法，共 12 例。异根 Own 传参后改为归还仍持有的接收者。离线宿主接受 8 例，另 4 例的诊断主区间和接收者区间与三份固定编译器逐项相同。内核返回这两个区间。对移动冲突，宿主另从实际选中的消费函数签名取得 Own 形参声明区间。为 8 个接受实例加入读取返回对象字段的入口，三份编译器共执行 24 次，退出码均为 0、stderr 为空，stdout 给出相应返回根的字段值。跨块预留、字段接收者及不透明方法体仍待验证。

在仓库根目录运行以下命令可复现这 12 份源码的静态差分。将 `KOVENC` 指向待比对的固定编译器，每次轮换只需改变这一个路径。

```sh
cargo build --locked --offline --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml --example receiver_check
python3 -m scripts.loan_kernel.ir1_receiver_calls --compiler "$KOVENC" \
  --phase2-host scripts/loan_kernel/phase2_replay/target/debug/examples/receiver_check
```

报告记录两个可执行文件、模板和实际输入的 SHA-256。每行独立核对 v1 的冲突原因、源码区间和标签，以及离线宿主的冲突类别与区间。退出码 0 表示 12 个不同输入均一致，1 表示完整比对发现分歧，2 表示输入、工具或可比结果不完整。单侧失败时仍保留另一侧的判定。上述 24 次原生执行是独立的既有证据。

移动冲突的宿主记录还须含 `parameter`。原名和改名例分别为 `170..187` 和 `186..203`。旧宿主缺少该项时应重新构建，差分报告记为证据不完整；位置合法但与预期不同记为分歧。激活冲突仍只核对实参和接收者。

按模板和源码摘要复用四份历史编译器账本，新宿主对同一批 12 例逐项匹配。另用 `728508a6a9945587526865b741e373752c982a1c` 和 `b71aa5d43a89d1202d57a493e9607b90e40838fa` 各执行五份静态对照。加入同名重载和形参文本相同的无关函数后，交换声明顺序只改变形参区间。再插入中文注释、改名，三个区间均按实际源码匹配。改为交付异根并归还接收者时双方都接受。这五份对照单独计数。

**调用后立即返回。** [接收者检查](../../crates/lang-frontend-kernel/src/receiver.rs)先核对返回根和区间，再判断调用。调用成功时，唯一可能使返回根不可用的操作是内层 Own 交付。此时内核在返回名处报 `MOVE_UNAVAILABLE`，宿主用 `prior_move` 单列消费实参。该推断只适用于已初始化、调用与返回之间没有其他操作的根。

在上述差分命令末尾加 `--return-moves` 可单独验证四例。它只改变移动组的返回根，默认 12 例及 #518 分母保持不变。上述两版编译器各执行四次 `check`，均只报一条错误。宿主与保存的同输入诊断逐项匹配。

| 返回内层实参 | 对照结果 |
|---|---|
| 与接收者同根，原名或改名 | 预留期间已发生冲突，首错为 L0135，保留接收者与形参位置。 |
| 与接收者异根，原名 | L0131 指向 `326..332`，先前移动位于 `306..312`。 |
| 与接收者异根，改名并加中文注释 | L0131 指向 `352..361`，先前移动位于 `329..338`。 |

固定宿主 `2d983a8a26f1eb5f49b7ca84c76b3f0206030429` 分别配合前端 `bff0be0eef54f5d18b2581f1d2ee5301ee609570` 和 `3ade40a35266b790d56b90112f50001049a35e5d` 运行上述基线轮换脚本，各通过 9 项字段、5 项接收者和 9 项源码清理测试，零跳过。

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

在 macOS arm64、Rust 1.96.0 的 release 构建上，七次独立进程的中位数为深度 10 全图 670 µs、全左路径 1.25 µs。两次调用各自交付表中所列的不同覆盖范围。深度 11 的单路径仍交付预期 owner 和初始化点。回归另用两臂产生不同资源、条件消费至空出口的手写图，并在 Rust/Python 条件清理对照中核对两种 Rust 入口。 [定向验收](../../crates/lang-frontend-kernel/tests/selected_cleanup.rs)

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

`cleanup::return_flags(&checked)` 为至少在一个出口条件持有的槽分配标志，初值为 false。初始化置位，移出和同步调用的 Own 实参清位，整值转移先清来源再置目标。到达出口时按该出口摘要的逆声明序析构，无条件槽直接执行，条件槽读取自己的标志。一个槽有多个可能的初始化点时，实际持有的值只析构一次。输入限正常返回的无环根作用域图。[离线实现](../../crates/lang-frontend-kernel/src/cleanup/flags.rs)

在提交 `1e1c71be2794af4ff4fcd5f46f3e1174b258b9c8` 运行 `cargo test --locked --offline --manifest-path scripts/loan_kernel/rust/Cargo.toml --test uniform_returns return_flags::` 可重放 7 项定向测试。小图按实际路径执行标志写入并核对完整析构顺序；30 次分支合流的图只需为一个槽写一次标志。另在临时测试中用 512 个三前驱组合核对两个出口的来源集合与 2,048 条路径的持有者顺序。[定向测试](../../scripts/loan_kernel/rust/tests/return_flags/mod.rs) · [三前驱输入与独立期望](https://github.com/Halckon/Koven/blob/1c60710fc0cafeaa324fafd8b4bd1b401e7e1997/scripts/loan_kernel/rust/tests/uniform_returns.rs)

用 `cargo test --locked --offline --manifest-path scripts/loan_kernel/rust/Cargo.toml --test replay flag_plan::` 可把 Rust 计划的实际写入和出口动作交给 Python IR2 验证器。去掉 Own 实参的清位会重复析构，误清 Shared 实参或去掉替代资源的置位会泄漏，将条件析构改为无条件会析构未初始化槽。插入标志写入后，诊断仍按原图语句编号指向调用的正常返回块。IR2 对直接 Transfer 报告范围外；具体资源身份与析构顺序由上面的逐路径测试核对。[跨语言重放](../../scripts/loan_kernel/rust/tests/flag_plan/mod.rs)

两份 P0 编译器重新执行了上节的重初始化正例，10 行输出与冻结记录一致。原始单臂消费例和仅在部分消费路径重初始化的变体在两份工件上执行 `check` 与 `run` 均退出 2，原因为 `ownership analysis contains deferred codegen facts`。这两例的原生析构次数与顺序仍待验证。

### 从真实条件消费源码推导出口清理

单文件 Phase 2 宿主按已解析的声明、类型与字节区间，把带一个具名 Boolean 条件的 Unit 函数投影为四块正常控制流图。首片支持根作用域中的单字段词法资源、同步 Own 消费，以及直接构造新资源的根槽赋值。宿主核实资源析构只打印自身存储的 String 字段，消费函数体为空或只做标准字面量打印。遇到未知效果、复杂条件或插值时退出。投影只使用 AST、名称和基础 Phase 2 类型事实；所有权、标志和析构顺序由内核计算。[源码适配](../../scripts/loan_kernel/phase2_replay/tests/cleanup_input/mod.rs)

在条件消费主例中，共同出口先析构 `unrelated`，只有保留路径再析构 `original`。在消费后重新初始化的对照中，两条路径都持有 `original`，无需标志；实际清理动作分别指回初始声明和替代赋值的源码区间。连续两次移交时，内核在第二个实参报 `MOVE_UNAVAILABLE`。最初的宿主只接受同块移交后的赋值。现在也能投影仍存活的可变槽及不同路径占用状态发生分歧的赋值。[正反例](../../scripts/loan_kernel/phase2_replay/tests/source_cleanup.rs)

对 #519 原件分别变换假臂（省略、空块、单次字面量打印）和共同出口（隐式、显式无值 `return`），六种写法得到同一组按路径的析构动作。显式假臂取对应臂的源码范围，显式返回取 `return` 关键字范围。省略时分别取真臂或函数体末尾的零宽位置。运行 `cargo test --locked --offline --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml --test source_cleanup explicit_exit` 可核对源码位置和两条清理路径。#593 编译器上仅显式假臂配合显式返回的两例原生通过，其他四例仍报 deferred。[六格回归](../../scripts/loan_kernel/phase2_replay/tests/source_cleanup/explicit_exit.rs) · [原生基线记录](https://github.com/Halckon/Koven/pull/612)

宿主 `f2a1989873f3f8652060380eb5beb9e37409c76a` 从同一份 Phase 2 快照读取实际 `main` 的调用顺序、Boolean 实参和被选中的消费函数体。只有确认该函数接收一个 Own 参数、正常返回且仅打印字符串字面量，才能将其打印和该实例的析构放在调用方继续执行之前。空函数体也析构参数。普通打印、构造实参和析构均保留原始源码字面量。相同宿主配合前端 `bff0be0eef54f5d18b2581f1d2ee5301ee609570` 和 `0f4f642ac8ec702af4e371ea91a38713b6ba46c7` 分别通过 42 项测试。[输出回归](../../scripts/loan_kernel/phase2_replay/tests/source_cleanup/guarded_output.rs)

分别以显式空假臂和单次打印假臂、共同出口含尾部 `return` 的源码作为 `SOURCE`，以临时目录中的新 `.ko` 文件作为 `WITNESS`。在临时目录保存运行输出。生成程序复用原始字面量，包括转义。在 #593 的固定编译器上，显式空假臂的原件与见证均输出 9 行、71 字节，打印假臂均输出 10 行、82 字节。两组都与独立预期逐字节相同。改名、含重复文本和制表符的多次打印、空函数体、入口调换和重复调用四个控制也匹配。将 Own 参数继续转交另一函数的原程序可执行，宿主会拒绝生成见证。#519 原件与另三种 deferred 写法仍保留原生缺口。[原生编译器与六格基线](https://github.com/Halckon/Koven/pull/612)

```sh
set -eu
cargo run --quiet --locked --offline --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml \
  --example scoped_print_witness -- "$SOURCE" atJoin --guarded-main > "$WITNESS"
"$KOVENC" run "$SOURCE" > "$WITNESS.original.stdout"
"$KOVENC" run "$WITNESS" > "$WITNESS.stdout"
cmp "$WITNESS.original.stdout" "$WITNESS.stdout"
```

[槽间移交回归](../../scripts/loan_kernel/phase2_replay/tests/source_cleanup/guarded_output.rs)在真臂依次执行 `original = unrelated` 和 `original = original`。覆盖释放旧实例，自赋值后仍按源实例生成析构输出。#593、#600 的固定编译器运行见证均得到预期的 63 字节。原件的 `check` 和 `run` 均因待补全的 codegen facts 退出 2。将 `unrelated` 改成可变槽并在真臂末尾追加 `unrelated = Resource("refill")` 后，两份工件运行原件和见证均得到相同的 70 字节。

宿主提交 `e496c7bf9ecc91adc39a04fdbf99a82b4fe68fb7` 分别配合前端 `bff0be0eef54f5d18b2581f1d2ee5301ee609570` 和 `7ef825c1a5ca9c07f7d51dc4504a80542627b966` 运行 `cargo test --locked --offline --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml`，各通过字段 9 项、源码清理 7 项。两份 P0 编译器对重初始化例及其改名变体均输出冻结的 10 行，原始条件消费例的 `check` 和 `run` 仍报 `deferred codegen facts`。[重初始化源码](../../scripts/loan_kernel/differential_cases/cleanup-reinitialized-after-join.ko) · [冻结的原生输出](https://github.com/Halckon/Koven/blob/dc1dfd8405be99af148323038d7c5f9419266964/scripts/loan_kernel/differential_cases/cleanup-reinitialized-after-join.stdout)

两项跨语言回归把同一批源码生成的 Rust 出口计划交给 Python IR2 析构检查器。两份原计划均通过。删除条件消费臂的标志清除后，检查器在共同出口报告槽 0 的 `DOUBLE_DROP`。删除重初始化例中槽 0 的出口析构后，检查器在同一出口报告 `LEAK_ON_RETURN`。[差分测试](../../scripts/loan_kernel/phase2_replay/tests/source_cleanup.rs)

另在临时矩阵中对两个可变根槽分别选择保留、移交、移交后重新构造，并交换两槽的操作顺序，去重后得到 13 份源码。26 条离线路径的标志、逆序持有者和初始化区间均与逐例预期相符。两份 P0 编译器各有 5 例可运行且输出逐字节匹配，其余 8 例的静态检查和原生运行都返回相同的 deferred 错误。

### 覆盖时析构旧实例

`ReplaceFresh` 表示同类型新资源的 RHS 已正常完成，即将提交给指定可变槽。声明仍用 `Init`。内核根据赋值点的占用状态决定是否析构旧值；新值的身份取自这次赋值的位置。具体轨迹用 `Overwrite` 记录被替换的旧实例，返回清理接口只列出出口仍持有的实例。[覆盖轨迹回归](../../crates/lang-frontend-kernel/tests/fresh_replacement.rs)

在条件移交后合流再赋值，两条路径在共同出口都持有新实例。只有保留旧实例的路径在赋值点执行析构，因此标志要在提交新值前查询。Rust 计划同时给出覆盖位置、旧值来源、占用条件与后续标志写入。Python IR2 执行计划时，遗漏提交前的析构会报 `OVERWRITE_WITHOUT_DROP`，改成无条件析构会报 `DOUBLE_DROP`。在后续还有条件出口的图上，删掉赋值后的置位会报 `LEAK_ON_RETURN`。[标志与来源测试](../../scripts/loan_kernel/rust/tests/flag_plan/mod.rs)

两份固定 P0 编译器均静默通过连续覆盖源码的静态检查，原生运行的 10 行输出逐字节吻合。在覆盖路径上旧实例依次打印 `original`、`first`，合流后依次打印 `join`、`unrelated`、`replacement`。对条件移交后在合流点覆盖的同一份回归源码，两者的 `check` 和 `run` 均以 `deferred codegen facts` 退出 2；其原生顺序仍缺证据。

单文件宿主可以从直接资源构造或同一文件内已解析的零参工厂取得新实例。工厂须正常返回精确的 Owned 资源类型，函数体仅含标准字面量打印，末句直接返回已核验的资源构造。宿主保留每条打印和构造字面量的源码位置。对同一工厂调用两次，两次赋值产生两个实例身份。这个零参切片只接受新构造；单个 Own 形参的边界见下文。[工厂投影](../../scripts/loan_kernel/phase2_replay/tests/cleanup_input/roots/factory.rs) · [正反例和实例断言](../../scripts/loan_kernel/phase2_replay/tests/source_cleanup/factory.rs)

宿主提交 `8fac0a63059c84846ee1791dd6267c7f0bebffd2`。保留[原生样例](../../scripts/loan_kernel/differential_cases/cleanup-live-replacement.ko)全部函数，仅在入口删掉最后的标记打印和 `replaceByHandoff()` 调用。用 `scoped_print_witness FILE replaceIf --guarded-main` 生成见证，分别在 `728508a6a9945587526865b741e373752c982a1c`、`0f4f642ac8ec702af4e371ea91a38713b6ba46c7` 对应工件上运行原程序和见证。两者都匹配[冻结输出](../../scripts/loan_kernel/differential_cases/cleanup-live-replacement.stdout)的前十行（79 字节）。真臂先打印 `evaluate fresh` 再析构 `old`，假臂将 `old` 保留至 `join` 后。无打印、同值 Unicode 打印加转义、连续两次覆盖三个控制也在两个工件上逐字节匹配。原样保留三次调用的入口可原生输出全部 17 行；此提交的宿主遇到第三次调用时拒绝生成见证。

入参与返回值为同一名义资源类型时，单个 Own 实参的工厂可以把已接收的资源交给一个已解析的 Unit 消费函数，再直接构造新实例返回。宿主把调用方实参移入一个有显式寿命的形参槽；内层消费读取这个形参，归因到工厂体的调用和实参区间。先后调用同一工厂会再次打开已关闭的形参槽。消费调用前后的字面量打印分别跟随真实程序点。这个返回新构造的形态须完成消费。直接归还原形参的同槽形态另见下文。[移交回归](../../scripts/loan_kernel/phase2_replay/tests/source_cleanup/factory.rs)

宿主提交 `bdaa47eafbc8f6ff173aed7d68dfb5dadf7cdb04`，形参绑定的内核提交 `cad6f9eae687465d84dc984b8158defb67c86f80`。用相同两个固定工件复跑，在真臂调用一次同根工厂，原程序和见证都输出 11 行、91 字节；重复调用并在内部消费前打印，均输出 16 行、161 字节，两组结果各自逐字节一致。

若把真臂改为先消费兄弟槽再将它交给工厂，离线内核在外层实参的第二次使用报告 `MOVE_UNAVAILABLE`。若将仍持有资源的兄弟槽交给工厂，离线轨迹先析构该兄弟实例，工厂返回后才析构覆盖目标；两版编译器在这个**条件分支**样例上的 `check` 与 `run` 均因 `deferred codegen facts` 退出 2。即使先消费覆盖目标，原生结果也相同。此项保留为原生缺口。

同一入口的混合对照将 `sibling` 改成可变槽，真臂先执行 `original = sibling`，再执行 `sibling = fresh()`。#593 和 #600 的固定工件均通过检查，原件与见证逐字节匹配 79 字节预期。真臂先析构 `old`，然后打印工厂求值标记，合流后依次析构新实例和移交的 `sibling` 实例。

回填后追加 `original = afterHandoff(original)`，工厂接收先前从兄弟槽移来的实例。#600 和 #631（`11b3ad55735f4a035f8c774b430da1817f5c3501`，工件 SHA-256 `e4cfb048c4d8e2208b58e53b9b5614cf9183ece7a90be0bd86a082e83cd68262`）的原件与见证均匹配 119 字节预期。省去回填并改交已移空的 `sibling` 时，两份工件首报 L0131，主区间与内核的调用方实参一致。上述条件分支中直接交付兄弟槽且不回填的原生缺口在这两份工件上仍存在。

`unique_prior_move` 在 `BindOwn` 处按调用方实参区间记录移交。进入工厂后，形参在自己的词法槽内追踪。绑定失败时，诊断恢复为形参补出的状态不能成为先前移动的证据。[循环与形参回归](../../crates/lang-frontend-kernel/tests/scoped_storage.rs) · [工厂实参回归](../../scripts/loan_kernel/phase2_replay/tests/source_cleanup/factory.rs)

在 `cleanup-live-replacement.ko` 的双分支入口中，将真臂改为消费、槽间移交或工厂接收 `sibling`，随后再次交给工厂。按原声明顺序，三例的先前移动与 L0131 主区间分别为 `527..534 → 568..575`、`530..537 → 570..577`、`543..550 → 584..591`。连续交付三次时，两次失败都指向首次交付，单失败查询返回 `None`。四例各将工厂定义放在调用前后，#600、#631 共 16 次静态检查，主区间、移动标签和形参声明标签均与源码一致。

完整入口使用 `scoped_print_witness FILE replaceIf --replacement-main`。宿主读取真实 `main`，按出现顺序重放已选中的布尔调用、同文件的直接零参 Unit 块调用和标准字面量打印。零参调用沿一条正常返回路径重放，提前终止后还有语句、调用未知目标或未建模的嵌套调用时拒绝生成。相同打印文字仍保留各自的源码字节区间。[入口回归](../../scripts/loan_kernel/phase2_replay/tests/source_cleanup/replacement_main.rs)

固定宿主 `794d37dfe1e4c1b7270860683e5826746a6d210a` 保留原样例全部三个入口调用。`728508a6` 和 `0f4f642a` 对应工件分别对原程序和生成的见证执行 `check`、`run`，均退出 0，stderr 为空，输出逐字节等于冻结的 17 行、162 字节（SHA-256 `85b54fc479d5d3aa81e684d95f0a808e3877ec4c61d9ea3e79fd00dc23a5fc39`）。另八个正对照覆盖入口逆序、重复调用、没有工厂打印、空串、相同 Unicode 文字和转义、内部消费前后打印、不同结果标签，以及**直线调用方**中移交兄弟槽。九例在两版上共 18 组原件与见证的输出一致。

另有三份合法源码分别返回原有形参或命名局部。原生均可运行，此版本宿主按直接构造合同拒绝生成见证。返回已经消费的形参则在两版原件均触发 L0131，宿主也拒绝生成。上述结果单独记录，首批 #518 分母和 #519 的原生缺口继续沿用。

在 #600 和 #631 工件上复跑上述九例，另将最后一次零参调用改为槽间移交、零参工厂回填，再交给 Own 工厂。十例的原件和见证均与各自预期逐字节一致，新增例输出 190 字节。若省去回填并交付已移空的槽，两份工件首报 L0131，宿主指向同一实参并拒绝为整个入口生成见证。

### Own 形参直接归还同一根槽

宿主提交 `6caf7682ee7b35d815c9b4374e3c7e4693c71d8f` 支持 `original = passthrough(original)`。工厂可打印字面量，末句须直接返回唯一且未消费的 Own 形参。调用方实参与目标的槽身份相同，`BindOwn` 后该槽已空。返回时把原实例从形参移回，再关闭空形参槽。连续往返两次时，两个分支的出口仍引用最初声明的构造位置，每个实例均只析构一次。[实例与出口轨迹](../../scripts/loan_kernel/phase2_replay/tests/source_cleanup/factory.rs)

保留完整入口，将工厂改为直接归还形参。`728508a6` 和 `0f4f642a` 对应工件对四组原件和见证执行 `check` 与 `run`。单次归还为 15 行、139 字节；连续归还为 16 行、156 字节；无打印为 14 行、122 字节；重复 Unicode 打印为 16 行、130 字节。八组原件与见证的 stdout 各自逐字节匹配。该提交分别拒绝返回已消费形参、向另一仍占用的根槽归还形参，以及返回命名的新构造局部。

### Own 形参归还到另一个槽

对 `original = passthrough(sibling)`，工厂直接返回唯一且未消费的形参，函数体可打印字面量。返回操作数把原实例移入调用点的临时槽。形参关闭后，调用方用 `ReplaceFrom` 提交赋值，目标若仍持值就在此处析构旧实例。真臂的出口由 `original` 析构原来的 `sibling` 实例，假臂仍按逆声明序析构两个原实例。显式寿命用路径轨迹核对，DAG 返回摘要仍限制在根槽。[投影](../../scripts/loan_kernel/phase2_replay/tests/cleanup_input/roots/factory.rs) · [合流轨迹](../../scripts/loan_kernel/phase2_replay/tests/source_cleanup.rs) · [回填与重复交付](../../scripts/loan_kernel/phase2_replay/tests/source_cleanup/factory.rs)

以 `cleanup-live-replacement.ko` 的打印析构体为基础，两个可变槽分别持有 `old`、`sibling`，工厂打印 `pass` 后归还形参，调用方最后打印 `join`。交叉检查直线与布尔分支、目标占用与预先消费、单次交付与回填后再次交付。分支入口依次执行真、假两臂。真臂只交付一次时，两版见证分别按目标状态输出 39 或 47 字节，原件均因 `deferred codegen facts` 退出 2。交付后回填 `Resource("next")`，原件与见证均匹配 44 或 52 字节。

加入同槽往返、反向归还、合流后操作和拒绝对照，共 31 份源码。#600、#631 分别执行 `check` 和 `run`。每版 20 份见证均匹配预期，13 份原件逐字节一致，另 7 份原件保留上述原生缺口。其余 11 份宿主拒绝生成见证，其中 5 份再次交付已移空的根，`MOVE_UNAVAILABLE` 与 L0131 的主区间相同。在该次对照的宿主 `bb393dd3` 上，工厂另有局部时仍不能直接返回形参。

### 返回在工厂内构造的局部资源

宿主提交 `531cf2ec37eff89fdf699fe48d0e4a4a09ae6c54` 支持工厂声明一个不可变的局部资源并直接返回该局部。零参工厂可在构造前后打印；单个 Own 形参的工厂可以在消费形参之前或之后构造返回值。宿主根据声明身份识别返回的局部，`Init` 的源码区间指向实际构造表达式。工厂完成打印和消费后，`ReplaceFrom` 把同一个实例交给调用方目标，再关闭空槽。连续调用同一工厂，两次构造具有相同的源码区间和各自的初始化站点。回归分别核对覆盖和出口析构选中的站点。[工厂实现](../../scripts/loan_kernel/phase2_replay/tests/cleanup_input/roots/factory.rs) · [源码与轨迹回归](../../scripts/loan_kernel/phase2_replay/tests/source_cleanup/factory_local.rs)

用 `scoped_print_witness FILE replaceIf --replacement-main` 重放完整入口。七份源码分别覆盖零参工厂、Own 工厂、两者都返回局部、先构造再消费、消费兄弟槽、重复调用以及在构造后打印 Unicode 和转义文字。前五份各输出 17 行、162 字节，后两份分别为 19 行、190 字节和 20 行、182 字节。固定工件来自 `728508a6a9945587526865b741e373752c982a1c`、`0f4f642ac8ec702af4e371ea91a38713b6ba46c7`、`9ffb63d766cabfa755d38098b565d8d33eedc2f5`。21 组原件与见证分别通过 `check` 和 `run`，运行输出与各自独立预期逐字节一致。该版本拒绝可变局部、多个局部构造、返回其他实例、未消费的 Own 形参及未知效果。本组单独记录。

### 返回值移交与工厂出口清理

宿主提交 `e99ef1d7d22e3f3e4a3f954be4d2ca99a74c8931` 支持返回一个具名构造局部时由工厂自动清理仍持有的 Own 形参。返回时，`Transfer` 在真实 `return` 操作数处把实例移入调用表达式的临时槽。宿主依次关闭已空的局部和形参，随后通过调用方赋值处的 `ReplaceFrom` 安装返回值。该操作的 RHS 区间指向实际工厂调用。两个相邻调用可返回源自同一行构造代码的不同实例，各自的返回槽由调用点区分。[位置、身份和拒绝回归](../../scripts/loan_kernel/phase2_replay/tests/source_cleanup/factory_local.rs)

在原样例第三个调用中，删除内部 `consume(previous)`，改为返回具名的新局部。传入覆盖目标自身时，工厂关闭形参回收旧实例，调用方安装返回值时该目标已空。传入兄弟槽时，工厂先回收兄弟实例，调用方再回收此前的目标。保留构造后打印的异槽对照依次输出 `after construct`、`sibling`、`handed off`、`join`、`handoff result`。#593 和 #600 两个固定工件分别以同槽、异槽和有无构造后打印检查了四份源码，两组版本的原程序与见证输出均逐字节一致。工厂再声明其他待析构局部时，两份原生工件均能执行；此版本的宿主拒绝生成该形态的见证。

在仅调用两次 `replaceIf` 的入口中，真臂先执行 `original = fresh()`，再执行 `original = sibling`。工厂直接返回构造或经局部返回时，第二次赋值都应在合流前析构工厂实例一次。#600、#631 工件运行两种见证均得到预期的 79 字节，原件因待补全的 codegen facts 退出 2。将源槽改为可变并在真臂末尾追加 `sibling = Resource("refill")` 后，原件和见证均匹配 86 字节预期。

工厂含多个不可变资源局部时，宿主 `d43724e4c519e4af2e12b13b7ecb2e3e956edc7a` 按实际返回符号选择其中一个。返回实例进入调用方的临时槽；其余资源在工厂出口按声明逆序析构。尚未消费的形参随后析构。回归覆盖返回第一、中间、末项，两个调用站点使用相同 UTF-8 标签的构造，以及额外局部属于另一种已核验析构体的资源类型。[局部退出回归](../../scripts/loan_kernel/phase2_replay/tests/source_cleanup/factory_scope.rs)

在 #593 与 #600 两个固定编译器上，交叉选择三个返回目标、是否在工厂内部显式消费形参，以及调用方传入赋值目标或兄弟槽，得到 12 份源码。原件和见证的 `check` 与 `run` 均退出 0，24 组运行输出各自符合逐字节预期。未显式消费时输出 18 行、146 字节，显式消费时输出 19 行、154 字节。例如返回中间局部并隐式消费兄弟槽时，构造后先打印 `ready`，工厂依次析构 `last`、`first`、`sibling`；调用方覆盖时析构 `handed off`，在 `join` 后才析构返回的 `middle`。可变或间接构造的工厂局部和未核验的调用效果仍保留拒绝样例。

### 工厂构造局部后归还 Own 形参

工厂可在构造上述局部后直接返回尚未消费的 Own 形参。宿主按返回名称绑定的声明选取实例。同名局部遮蔽形参时，返回该局部。只要有局部，返回实例就先进入调用点的临时槽，工厂逆序关闭局部，再关闭形参，最后由调用方提交赋值。无局部且归还到原槽时仍直接移回。[归还与遮蔽回归](../../scripts/loan_kernel/phase2_replay/tests/source_cleanup/factory.rs)

在[完整入口](../../scripts/loan_kernel/differential_cases/cleanup-live-replacement.ko)中，将 `afterHandoff` 改为依次构造 `first`、`middle`、`last`，打印 `after build` 后直接返回 `previous`。同槽与异槽两例均输出 152 字节。传入 `sibling` 时，三个局部按逆序析构，然后才析构被覆盖的 `handed off`，在 `join` 后析构归还的 `sibling`。

#600 和 #631 分别对 16 份原件和 11 份打印见证执行 `check`、`run`。每版 11 份见证均匹配预期，含空目标、重复归还、遮蔽和混合局部类型。10 份对应原件的输出逐字节相同。仅保留布尔入口的两次调用并在真臂将 `sibling` 经工厂交给 `original` 时，见证输出 81 字节，原件因 `deferred codegen facts` 退出 2。将源槽改为可变并在真臂末回填 `Resource("refill")` 后，原件和见证均输出 88 字节。另 5 份未生成见证，分别为返回已消费形参、有局部时直接返回新构造、名称未解析、类型不符及不完整表达式。

### 工厂内的整值移交

直线工厂的不可变 `val` 可以从 Own 形参或先前声明的同型局部取得整值。词法块和工厂共用初始化投影。直接构造登记实例，名称移交沿用原构造点。工厂退出时，仍持有资源的局部按声明逆序析构。返回实例先进入临时槽，关闭工厂局部和形参后才提交调用方赋值。[投影](../../scripts/loan_kernel/phase2_replay/tests/cleanup_input/roots/factory.rs) · [重复调用](../../scripts/loan_kernel/phase2_replay/tests/source_cleanup/factory_local.rs)

进入形参和交付返回临时槽都使用 `BindOwn`。跨调用边界继续执行以源操作数成功交付为前提。曾复现工厂排在调用方之后时，空返回槽在调用表达式上产生更靠前的派生错误。回归调换两函数的声明顺序，核对重复读取处的槽和字节区间。工厂内部普通移交沿用 `Transfer`。显式消费形参后直接返回该形参仍由投影层拒绝。[诊断和析构顺序](../../scripts/loan_kernel/phase2_replay/tests/source_cleanup/factory.rs)

#600 和 #631 各对 31 份原件执行 `check` 和 `run`。12 份正例与各自打印见证逐字节相符，14 份拒例的首个 L0131 与离线拒绝落在同一读取区间。另 3 份合法输入超出投影范围，分别涉及可变局部、消费局部和嵌套调用。其余两份原件均因 deferred 退出 2，条件异槽移交后源槽留空的见证输出 63 字节，#519 见证输出 71 字节。回填源槽的正例原件和见证均输出 70 字节。#519 原生缺口继续单列，#518 基线仍为十例。

### 单个 Own 形参的命名实参

例如 `original = passthrough(previous = sibling)`，宿主沿用 Phase 2 选中的工厂声明和实参映射，从 `sibling` 绑定的槽移交资源。即使调用方另有同名的 `previous`，标签也只标识形参。重复移交的诊断指向值表达式，跳过标签、等号和注释。此处仅接收无模式标记的直接局部名称。构造、普通消费和打印仍各自检查调用形状。[工厂入口](../../scripts/loan_kernel/phase2_replay/tests/cleanup_input/roots/factory.rs) · [同名、重载和拒绝回归](../../scripts/loan_kernel/phase2_replay/tests/source_cleanup/factory.rs)

#600 和 #631 各复放 72 份源码。6 份位置实参对照的打印源码与 #650 一致，新增 44 份可投影，另有 11 份未通过前端、11 份超出投影。核对了 68 处绑定。17 份投影拒例的首错与 v1 一致，并核对原生诊断的 18 处移交来源和 17 处形参位置。连续失败时 v1 可追加恢复诊断。33 份成功投影中，每版有 29 对原件与打印见证输出逐字节一致。其余 4 份条件兄弟槽原件因 deferred 退出 2，仅核对见证的预期顺序。#519 原生缺口继续单列。

### 具名资源槽之间的赋值

源码宿主从 Phase 2 的赋值描述、声明身份、实例化类型和右值字节区间提取 `target = source`。离线内核先取出右侧已持有的实例，再析构目标剩余的旧实例，最后把右侧实例放入目标。同槽赋值保留原初始化点和持有状态。异槽赋值允许覆盖可变目标；原有 `Transfer` 仍要求目标为空且与源不同。[核心回归](../../crates/lang-frontend-kernel/tests/owned_slot_assignment.rs)

按源码生成的计划在 Rust 中核对各路径的持有槽、实例身份和析构顺序，在 Python IR2 中分别核对 RHS 移出、覆盖前的析构、提交赋值和标志更新。漏清右侧占用标志会在返回点触发 `DOUBLE_DROP`，漏掉活目标的覆盖析构会触发 `OVERWRITE_WITHOUT_DROP`。条件移交旧目标后在共同出口赋值，只在仍持有旧目标的路径析构。[正反例与源码输入](../../scripts/loan_kernel/phase2_replay/tests/source_cleanup/slot_assignment.rs)

两份固定 P0 编译器对同槽赋值、合流后确定执行的异槽赋值都静默通过 `check`，`run` 分别输出一致的 8 行和 9 行。对同槽或异槽的已移交 RHS，均返回 1，`L0131` 指向右侧名称，附注指向先前消费的位置。仅在一个条件臂内从另一槽移入时，两份编译器的 `check` 和 `run` 都报 `deferred codegen facts` 并退出 2，包括先消费目标再进行赋值的变体。这两例保留为原生缺口。在赋值的条件臂内重新填充源槽后，两种变体在两份编译器上均通过，9 行和 10 行输出逐字节吻合。出口先析构新填入源槽的实例，再析构已移入目标的原实例。

在错误图中，两槽可能恰好互补。此时逐槽的“可能持有”不足以决定后续操作的诊断位置。遇到异槽赋值两侧都只在部分路径持有时，内核按可达的具体入口状态复核拒绝位置。重算以不同的（块、入口状态）数乘槽数计费，超过 4096 单位返回 `Unsupported`。正常赋值沿用原有数据流。独立的两槽具体状态模型核对了 117,128 张无环图和带回边图，接受、错误类别和首个拒绝位置一致。

## 一层 Shared 包装的被调方来源

Rust 的 `return_origin::check` 从 leaf 实际返回的稳定字段出发，核对该字段的实例化归属与结果类型，并对照 leaf 声明的来源形参。对 wrapper 的一或两个正常返回，按每个调用的实参位置映射这同一个字段。全部返回都符合各自的 `from` 声明时，才交付 wrapper 的来源证明。两个 Shared 实参可引用同一个 wrapper 形参。内核只读宿主交付的字段、借用形参身份和完整出口集。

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

### 单文件调用方的后续诊断

[直线调用方](../../crates/lang-frontend-kernel/src/return_origin/caller.rs)的 `diagnostics` 先验证整条事件流，再按顺序给出每次拒绝。借用存续期间，L0135 指向所选来源形参对应的实参，即使两个实参是同一局部也要区分出现位置。被拒绝的交付不消费该局部。借用结束后可以移交，后续 L0131 始终指向该局部首次成功的移交。各次拒绝另附本次消费形参的位置。原有查询继续返回首错或成功时的来源、字段与结束位置。这里没有合并不同分支的诊断。

将上文两组各 160 份输入与留存的静态记录逐条对照，144 份接受、176 份拒绝，其中 24 份有两条诊断。历史记录未单列工件身份，本次仅重放离线查询。另从[借用中消费的样例](../../scripts/loan_kernel/differential_cases/wrapper-origin-live-source.ko)派生八份新源码。用 s、o、r 分别表示 `consume(source)`、`consume(other)`、`println(view)`，替换绑定后的语句。

- 原调用用 ssrss、oosross、osorsos、orss、sors。
- 改为从第二形参返回并用 `leaf(source, second)` 转发，逆序具名传入 `second = other, source = source`，执行 soosroo。
- 逆序具名传入 `second = source, source = source`，分别从第一和第二形参返回，均执行 ssross。

固定 `728508a6a9945587526865b741e373752c982a1c` 和 `b71aa5d43a89d1202d57a493e9607b90e40838fa` 各检查这八份源码，每版均拒绝八份并给出 23 条诊断。合计 328 份输入的首错或成功结果符合预期，223 条诊断的顺序、错误码、主区间、起因和形参区间均匹配。局部身份按主区间对应的声明核对。未重跑原生执行。运行 `cargo test --locked --offline --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml --test origins caller_cases::` 可复验仓库中的[同根双实参与范围外输入](../../scripts/loan_kernel/phase2_replay/tests/caller_cases/mod.rs)。

轮换 Git 基线时，直线调用方和普通字段共用同一个测试对照。调用方有 15 份可完整投影的单文件样例。6 份正例要求前端所有权结果通过验证，7 份单错和 2 份三错逐条核对诊断。标签角色按当前英文消息识别，措辞变化也会触发复查。局部编号、字段身份和借用终点仍由离线测试核对。投影失败的输入单独断言，不计入这 15 份。该对照不覆盖跨文件或分支，也不要求本机安装固定编译器。

### 一级字段重借的 Rust 首诊断

在提交 `4603f47d26655c64818857c8496dfa6942dd72f5` 运行 `cargo test --locked --offline --manifest-path scripts/loan_kernel/rust/Cargo.toml --test field_reborrow`。独立的 [field_reborrow 检查器](../../crates/lang-frontend-kernel/src/field_reborrow.rs)接收同一个活跃整值父借用、两个按位置传递的一级字段、字段声明可写性和形参模式。普通 class 身份、父权限在调用期间活跃及直接同步 Unit 调用由宿主证明。六项测试覆盖同字段与不同字段、读写顺序、首个错误、非法来源区间，以及同一字段在不同实例化类型中的身份。

固定较早主干 `bff0be0eef54f5d18b2581f1d2ee5301ee609570` 的编译器（SHA-256 `f581b8de85ea2625a665600a150e4b1ab44623ffb6b26b58dde0a1cdd9277b72`）与 #526 合入点 `387614cdd27b201846d351a65388621b8ff8ee3f` 的编译器（`4b90709355ec458a0170c1c067f02a3bad9cbd3e10136fabc13c0755707dbe52`）。用两份工件分别检查 64 份 `String` 字段源码，变化项为父借用模式、两个字段的可写性、两个形参各自的模式和第二个实参选中的字段。另以源码锚点向 Rust 检查器交付相应的声明与调用输入。每份编译器均有 21 例接受、37 例首报 L0134、6 例首报 L0135，首条错误码及主位置、来源、所选形参三个区间与 Rust 逐例一致。较早实参为 Inout 时，L0135 的来源只覆盖其 `&`；为 Shared 时覆盖完整字段表达式。

11 例在完整编译器中另有第二条 L0134。Rust 接口只交付首条拒绝。本片验收限于静态判定和来源位置；字段写入及条件析构的原生效果分别保留原有验证缺口。

### 从 Phase 2 源码快照重放整值借用与交付

从 #518 的 `move-after-shared-call.ko` 和 `move-during-shared-call.ko` 取得已通过名称和类型检查的源码快照。宿主按声明符号标识两个直接构造的局部，按所选二元 `Unit` 函数的形参和源码实参生成一次 Shared/Own 调用，将直接返回名称投影为该局部的最后一次 Move。这里只检验调用者中的局部可用性。可运行 `cargo test --locked --offline --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml --test whole_calls` 重放。 [宿主与回归](../../scripts/loan_kernel/phase2_replay/tests/whole_calls.rs)

| 源码中的操作 | 独立内核与固定 v1 工件的观测 |
|---|---|
| 借用 original、交付 unrelated，再返回 original | 接受。 |
| 借用 original、交付 original | 两者分别报 `LOAN_CONFLICT` 和 `L0135`，主区间 `209..217`，借用区间 `199..207`。v1 另外提供所选形参的声明区间 `65..85`。 |
| 正例只将返回名改为 unrelated | 两者分别报 `MOVE_UNAVAILABLE` 和 `L0131`，主区间 `231..240`。v1 的先前移动标签位于 `209..218`。 |
| 交换调用的两个局部，再返回仍可用的 unrelated | 接受。在可执行对照中读取返回值的 id，得到第二个构造值 2；原正例得到第一个构造值 1。 |

四份固定编译器逐一检查原例、改名、不同名义类和反转交付等八个输入，32 次静态对照吻合。每份工件另对四个接受输入加上读取返回字段的 main，16 次原生运行均按返回身份输出。宿主范围为同文件、整值局部、直接位置实参和空的同步被调函数。投影到字段的借用另有专项验收。

**整值命名实参。** [整值调用宿主](../../scripts/loan_kernel/phase2_replay/tests/whole_call_input/mod.rs)现在也接受一个 Borrow、一个 Own 的命名调用和合法的位置与命名混用。按源码顺序交付两个值表达式，按各自选中的形参取得模式、类型和声明区间。诊断锚点只覆盖值表达式。这组 Borrow 和 Own 配对限单次调用。构造和字段调用仍要求位置实参。[求值顺序回归](../../scripts/loan_kernel/phase2_replay/tests/whole_calls/named.rs)

以 #655 为父版，交换声明和求值顺序，并加入同根、返回已交付根、改名和不同名义类型的变体。用 `9ffb63d7` 和 `11b3ad55` 两份固定编译器对照 30 份源码，宿主判定及首错主区间均匹配。

- 10 份通过。各补一个读取返回对象字段的入口，两版运行都打印预期的 `one`。
- 5 份先借再移，同根交付报 L0135。内核给出借用冲突及借用位置。
- 5 份先移再借，同根读取报 L0131。内核给出 `LOAN_UNAVAILABLE`。上述两组第二实参所选形参的声明区间均与 v1 标签匹配。在该父版上，借用失败的先前移动位置只有 v1 给出。
- 10 份在返回处报 L0131。内核给出 `MOVE_UNAVAILABLE`，唯一消费位置均指向对应的 Own 值表达式。

**整根独占借用。** [源码回归](../../scripts/loan_kernel/phase2_replay/tests/whole_calls/exclusive.rs)覆盖两个直接构造的纯移动根、一次或相邻两次空体同步二元 Unit 调用和直接返回。两次调用必须选中同一声明。至少一个实参是 Inout，另一项可为 Borrow、Own 或 Inout。按源码顺序检查，按解析结果定位形参。字段独占、额外移交、赋值、第三次调用和析构仍在这一组之外。

内核保留从 `&` 到根名末尾的完整操作数。逐条查询先检查值是否仍在。失败时主区间是根名，来源是先前交付。随后检查可变性和借用冲突，两者对独占实参均定位到 `&`，分别标注绑定声明和先前借用。两个独占实参即使指向同一根，各自的标记和所选形参仍独立。原图首错查询保留不可变优先的规则。

按编译器二进制 SHA-256 前缀区分证据。三份 `exclusive-call-*.ko` 复用 `4b907093` 的记录。既有 72 例中含 Inout 的 40 例复用 `2fba8389` 和 `e4cfb048` 的记录。六份补充文本由 `e4cfb048` 检查。单次调用共 49 份。固定编译器静态记录、同源前端和逐条查询的数量、代码、主区间及有序标签一致。17 份接受，27 份单错，5 份双错。

相邻调用另计 7 份，复用上轮范围外的 1 份，补测 6 份。固定工件 `e4cfb048`、同源前端和逐条查询均为 1 份接受、6 份拒绝，11 条诊断的代码、主区间及有序标签一致。借用在本次调用结束时释放。首轮因冲突未能交付的根可以在次轮交付，返回处只指向次轮。反过来，次轮先成功交付一个根、再借用已移走的另一个根时，两个根各自保留成功交付的位置。两次调用的形参顺序不同时，第二个调用点使用自己的形参序列。

另用同源前端库枚举相邻调用。首形参固定 Inout，次形参取上述三种模式。两个根各取 val 或 var。每次调用的两个实参独立选根，按位置正序或具名逆序书写。最后任选一根返回。共 `3 × 4 × 8 × 8 × 2 = 1536` 份，逐条对照均匹配。按零至四条诊断分组分别为 80、260、624、360、212 份。这组只用了库接口。

运行 `cargo test --locked --offline --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml --test whole_calls exclusive::` 可复查代表性正反例。此处不推断运行时写回或析构，不改变 #518 和 #519 的验收范围。迁到主干时只重跑了宿主回归，上述固定编译器记录和 1536 份库枚举沿用原件结果。

这个宿主也可重放 #518 的 `move-after-field-borrow-call.ko` 和 `move-during-field-borrow-call.ko`。它按所选存储字段的符号解析 `original.id`：声明名为 `19..21`，实例化类型为 `Int`，所属根仍是 `Resource`。不同根时返回保留的对象；同根时内核报 `LOAN_CONFLICT`，v1 报 `L0135`。两者的整值交付区间为 `207..215`，字段借用区间为 `194..205`。宿主从实际选中的第二个形参取得声明区间 `60..80`，与 v1 的标签吻合。配对的 `.lk` 独立图给出 `209..222 ← 195..207`。 [字段借用与交付的源级回归](../../scripts/loan_kernel/phase2_replay/tests/whole_calls/fields.rs)

字段借用和整值交付结束后，宿主可从同一份 Phase 2 快照读取一次对可变根的直接赋值。它核对目标声明和右侧构造的名义类型，把同类型的单个位置 `Int` 字面量构造投影成 `ReplaceFresh`。交换交付根、赋值目标和返回根得到八例。三份 P0 工件及 `9ffb63d7` 各验证六个可执行例，打印出的字段值分别对应原实例或新实例；两例返回已交付且未重新赋值的根，均在返回名处报 `L0131`，标签指回调用的 Own 实参。[字段调用回归](../../scripts/loan_kernel/phase2_replay/tests/whole_calls/fields.rs)

直接构造新值赋给根，再次调用同一声明时，宿主按第二次调用的两个实际操作数解析字段所属根和整值交付根。交换两次交付、赋值和返回各自选择的根，共 16 例。上述四份工件各接受 4 例，原生执行均打印预期返回对象的字段值；其余 12 例首报 L0131。其中 4 例在第二次调用中读取已移出的根，v1 主区间只覆盖字段名 `id`，内核的 `LOAN_UNAVAILABLE` 覆盖完整字段表达式。另 8 例在 Own 实参或返回名处失败，内核的 `MOVE_UNAVAILABLE` 与 v1 主区间吻合。

同一位置的赋值也可从两个具名根中移交一个已有实例。宿主按声明身份和名义类型核对右侧名称，将完整赋值区间与右侧名称区间分别交给 `ReplaceFrom`。交换首次交付的根、赋值右侧、目标及返回根，共得到 16 份源码。4 例通过返回目标根的可用性检查。8 例在右侧名称处首次失败，包含对已交付根的自赋值。另有 4 例在返回名称处首次失败，其中 2 例返回调用已交付的根，2 例返回刚移交给另一槽的根。三份 P0 工件和 `9ffb63d7` 的 64 次静态检查与首错主区间均吻合。16 次原生运行分别按实际交付的实例打印 `one` 或 `two`。当时的 `a2b71f27` 上，`unique_prior_move` 对这类图报告 `Unsupported`，首次移动的标签单独来自固定编译器。[字段调用后的槽间赋值回归](../../scripts/loan_kernel/phase2_replay/tests/whole_calls/fields.rs)

对新值赋值后第二次调用的 4 个字段读取反例，宿主现在从已解析字段访问的同一源码节点取得成员名称区间。它按根槽和完整实参区间匹配内核拒绝的位置，额外给出与 v1 主区间的对照。将字段改名并在访问中插入含同名文本及多字节字符的注释后，仍能定位实际成员名。借用冲突的主区间指向 Own 实参，冲突来源覆盖完整字段访问。交付或返回已移出根时，主区间指向该根的名称。

若在两次调用之间改为移交已有实例，且每次调用各自借用和交付不同的根，第一次调用后只剩一个可用根。交换首次交付、赋值右侧、目标、第二次交付和返回根得到 32 个反例。16 例在赋值右侧首次失败。其余例子赋值成功，第二次调用需要两个不同的可用根，其中 8 例在读取字段时失败，8 例在交付整值时失败。三份 P0 工件及 #600、#631的首错均为 L0131，主区间与宿主逐例吻合，字段读取按成员名对照。[连续调用回归](../../scripts/loan_kernel/phase2_replay/tests/whole_calls/fields.rs)

再让两次调用各自独立选择借用根和交付根，连同上述异根组合共 128 例。#600 和 #631 各报 72 次 L0135、56 次 L0131，首错主区间经成员名映射后均吻合。仍持值的同根调用在交付时冲突，来源覆盖完整字段访问。已移空的同根调用先在读取字段时失败。此组的 `unique_prior_move` 只返回 4 处唯一移动来源，均与 v1 一致。

四份固定 v1 工件分别比较八份字段调用源码，32 次静态观测一致。每份工件的四个接受例均用 main 读取返回对象的实际字段：两根初始化为 1、2 时，原正例得到 1，交换调用和返回的根后得到 2；不同名义类的例子得到 1，改用初值 9 的例子得到 9。16 次原生运行的输出均与对应预期逐字节匹配。这里只观察返回身份和字段值，合流条件析构仍由单独的原生记录跟进。

单次调用后槽间赋值、回填新值后再次调用这两组各 16 例，逐例在检查首错的同一份投影上核对 `unique_prior_move`。槽间赋值组有 8 例能定位唯一来源，其中 6 例指向调用的 Own 实参，2 例指向赋值右侧。回填后再次调用组有 6 例能定位唯一来源，其中 2 例指向第一次交付，4 例指向第二次交付。按各份源码计算字节区间，14 处均与三份 P0 工件及 `9ffb63d7` 的移动标签对应。槽间赋值对照原件在赋值前多一行注释，比较时扣除该行字节数。

每组另有 4 例通过。余下 4 例槽间赋值和 6 例重复调用都在首错之后又读到空槽。通过或有多处失败时查询均返回 `None`，即使两处失败指向同一次交付。槽间赋值的 4 份多错输入另用 `b71aa5d4` 检查，右侧和返回名各报一次 L0131，均指向首次交付。

固定宿主提交 `a34dc5ca1288919d79d227c1cdcacd2c15636ef2`，运行 `scripts/loan_kernel/replay_phase2_baseline.sh` 分别搭配前端 `bff0be0eef54f5d18b2581f1d2ee5301ee609570` 和 `728508a6a9945587526865b741e373752c982a1c`。两次宿主测试各通过 54 项，均含实际整值和字段调用的 14 项回归。

另将上述正反例的字段声明和访问从 `id` 同时改名为 `id²`。参考演算和独立 `.lk` 图仍分别接受正例、拒绝反例。固定的 v1 `728508a6` 对两份改名后的 `.ko` 均先给出词法或语法诊断，故这两项没有进入跨语言所有权比较的分母。

### 调用前移交到具名局部

在 #518 的 `move-after-shared-call.ko` 和 `move-after-field-borrow-call.ko` 中，紧接两次构造加入 `val saved = original` 或 `val saved = unrelated`。单次调用和返回都从三个局部中按解析身份选取操作数。宿主把右侧名称映射到 `Transfer`，新槽继承来源的名义类型和字段声明。返回 `saved` 时可以单独观察读取原根的失败。[源码回归](../../scripts/loan_kernel/phase2_replay/tests/whole_calls/fields.rs)

整根和字段各 54 例。固定工件 `9ffb63d7`、`11b3ad55` 各检查全部 108 例，8 例接受，76 例首报 L0131，24 例首报 L0135。18 处字段读取用成员名映射主区间，其余 82 处直接比较。首错均匹配。40 个唯一先前消费点逐字节匹配移动标签，含 8 个借用不可用例。另 36 个首报 L0131 的例子有多个失败操作，查询返回 `None`。为八个接受例追加读取返回字段的入口，两份工件共 16 次运行均按实际来源输出 `one` 或 `two`。

错误恢复有一处计数差异。8 例在同根借用与交付冲突后又返回该根，内核还记录一次返回失败，固定编译器只报告冲突。上述计数按首错统计。

### 从 Phase 2 源码快照取得字段重借输入

固定提交 `24a92099fae9e6b3f238a064ce116e0352e3d739` 后，运行 `cargo test --locked --offline --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml --test field_reborrow`。九项[定向测试](../../scripts/loan_kernel/phase2_replay/tests/field_reborrow.rs)在同一份已通过名称和基础类型检查的快照中解析父形参、普通 class、两个实参和所选形参。宿主用字段符号和声明名称区间定位主构造器中的 `val` 或 `var`，用已解析投影的类型处理具体泛型实例。隐式 `borrow`、交换读写次序、多字节前缀和字段改名均有回归。

四份原始源码各自产生完整输入，内核接受不同字段的读写；同字段冲突命中 L0135，只读父借用和只读字段命中 L0134。再把前述 64 份源码逐一交给宿主，得到的字段身份、可写性、形参和实参区间均与源码吻合，全部首条判定与位置复现两份固定编译器的结果。宿主仅检查所选 caller 中这一次调用的入参，目标函数取已解析签名。宿主读取的 Phase 2 产物和现有解析器均来自生产前端的只读 API。固定同一内核、宿主和语料，分别取较早主干 `bff0be0eef54f5d18b2581f1d2ee5301ee609570` 与 #538 合入点 `6504c641de949e6026f8f9a134457f040152a4e3` 的前端源码，在干净目录执行宿主全套测试，各通过 25 项，其中 9 项为本片。

### 更换编译器后重放 64 份字段重借源码

检出 `f10b52815eddb02c6d5d1379fb1048b4b76b111e`，从仓库根目录运行以下命令。

```sh
python3 -m scripts.loan_kernel.field_reborrow_matrix --compiler /path/to/kovenc
```

命令生成上节同一批源码，逐例核对 SHA-256，并把同一文件交给 Rust Phase 2 宿主和指定的编译器。仓库中的[冻结结果](../../scripts/loan_kernel/differential_cases/projected-reborrow-matrix.tsv)每行保存用例名、源码摘要、首码、主位置、来源、形参位置及额外错误数。报告包含实际工件哈希。发生差异时可以从 `failures` 定位具体权限组合和未匹配项。退出 0 表示所有项相符，1 表示观测与冻结结果不同，2 表示输入或工具未提供完整观测。

用上节两个已固定的 v1 工件分别实跑，均为 64/64；Rust 首条判定为 21 例接受、37 例 L0134、6 例 L0135。编译器各有 11 条额外错误，矩阵只核对其数量。当时的原型 CI 使用 `--rust-only` 在 Ubuntu 实际重放 64 份源码并与冻结结果核对；报告仅在实际调用 v1 时提供编译器身份和额外错误计数。

### 具名字段重借的绑定与求值顺序

固定离线宿主和内核到 `f7d2fa466d291b228ee03b194b9964cb5ae16319`。宿主从 Phase 2 读取实参绑定的形参下标，内核在两个实参都通过结构验证后按源码顺序检查权限。重放[字段测试](../../scripts/loan_kernel/phase2_replay/tests/field_reborrow.rs)的命令为 `cargo test --locked --offline --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml --test field_reborrow`。固定宿主、语料和内核，分别换用前端 `bff0be0eef54f5d18b2581f1d2ee5301ee609570` 与 `7e499b3306a77a7e411b78d8a2bf39c1df4f8b6b`，两次宿主全套各通过 28 项，其中 12 项为字段重借。

在上节 64 份源码的 `visit(A, B)` 调用上分别替换为 `visit(seen = A, target = B)`、`visit(A, target = B)`、`visit(target = B, seen = A)`，形参声明保持原序。P0 表中两份编译器及上节较早主干的工件均重放了 64 份原始源码和 192 份变体。三个工件各自对每种写法均有 21 例接受、37 例首报 L0134、6 例首报 L0135。每例的首码及主位置、来源和所选形参位置与 Rust 宿主一致。每份编译器在 192 份变体中另报 33 条错误，内核只报告首条。原位置语料及冻结结果未变。

迁移时检出带具名重放入口的工具提交 `a1521618993f92133ec08ff66cac17efefdf902c`，从仓库根目录执行 `python3 -m scripts.loan_kernel.field_reborrow_matrix --named --compiler /path/to/kovenc`。入口先核对 64 份位置源码的冻结摘要，再用实参求值顺序对应的位置用例重定位主位置、来源与形参位置。倒序访问不同字段时同时交换对照中的字段可写性。额外错误数按用例核对。三份固定工件各自得到 192/192，额外错误各 33 条。当时的原型 CI 使用同一入口的 `--named --rust-only` 检查首条判定及位置；编译器的额外错误数由带 `--compiler` 的运行提供。

在[不同字段的写入样例](../../scripts/loan_kernel/differential_cases/projected-reborrow-distinct-fields.ko)中，于 `relay(&h)` 返回后增加 `println(h.right)`。位置调用和倒序具名调用在三份编译器上均通过 `check`；六次 `run` 均退出 2，stdout 为空，报告 `frontend lowering failed with UnsupportedNode`。字段写回的原生输出及 #519 条件析构的原生缺口继续单独记录。

### 本地所有者字段借用的 Rust 重放

固定工具提交 `00097d2982afab6fb520616909f28ce5acb3560e`，从仓库根目录执行 `python3 -m scripts.loan_kernel.field_reborrow_matrix --owned --compiler /path/to/kovenc`。宿主读取无参 caller 的两条语句：用字面量实参构造一个普通 class，绑定到局部 `val` 或 `var`，随后立即把这个对象的两个一级字段传给同步 Unit 函数。局部声明、构造类型、实参根、字段和所选形参都取自同一份 Phase 2 快照。内核用同一套字段冲突规则处理本地根和已有父借用；后者还受父权限约束。

128 份位置及倒序具名源码合计 52 例接受、52 例 L0134 和 24 例 L0135。P0 两份工件及较早的 `bff0be0e` 工件与 Rust 的判定、首条诊断的主位置、来源和所选形参逐例吻合。该版矩阵只读取首条诊断。三个工件各报告 12 条额外错误，逐例数量与冻结对照一致。另用 [#562](https://github.com/Halckon/Koven/pull/562) 的 Python 中立图对同一批源文件核对判定、主位置和冲突来源，结果一致。原有 64 和 192 份父借用源码仍各自单独计数。

固定上述工具，分别从 `bff0be0eef54f5d18b2581f1d2ee5301ee609570` 和 `2c84731f66147e5201668ac6975da8e7181c12aa` 取前端源码，干净构建并执行宿主全套测试，各通过 31 项。当时 CI 的 `--owned --rust-only` 检查冻结对照与 Rust 的首条结果。[#562](https://github.com/Halckon/Koven/pull/562) 的独立原生程序另在调用方读取写回字段和兄弟字段。

### 两个字段实参的后续诊断

`field_reborrow::diagnostics` 接受同一份输入和按源码顺序排列的形参下标。两个实参都通过结构校验后，才逐项检查权限。写入被拒时，L0134 指向该次的 `&`、根绑定和所选形参。失败的写入不会建立借用。随后读取同字段时，只有先前写借用成功才报 L0135。原有 `check`、`check_with_bindings` 和矩阵命令仍返回首条判定。

使用上文生成器的相同源码，在前端提交 `481f24c4` 对应的源码版本上做了一次独立所有权对照。逐例核对完整顺序、错误码、主区间和两个标签的角色与区间。另核对原首错及冻结的额外错误数。

| 输入 | 接受 | 单条 L0134 | 两条 L0134 | 单条 L0135 |
|---|---:|---:|---:|---:|
| 父借用，位置实参 | 21 | 26 | 11 | 6 |
| 父借用，另三种写法 | 63 | 78 | 33 | 18 |
| 本地根，位置或逆序具名 | 52 | 40 | 12 | 24 |

共 384 份输入、304 条诊断。这个全量对照使用前端库。固定编译器的完整记录另计，64 份位置实参复用历史记录，四份逆序具名用 `b71aa5d43a89d1202d57a493e9607b90e40838fa` 的工件新做静态检查，其 SHA-256 与上文 #631 的 `e4cfb048` 工件相同。后四份分别覆盖只读父借用、两个只读字段，以及同字段先写再读时写入成功或失败。原生写回缺口保留。

原型 CI 现在用一次 `--frontend` 调用覆盖上述三组。每份源码只生成和投影一次。宿主用独立快照核对前端展示的完整诊断，Python 另按原冻结映射核对首错和额外条数。报告按组列出取得完整观测的 `compared`、与前端一致的 `frontend_matched` 和同时满足冻结预期的 `matched`。退出 0 表示全部吻合，1 表示有差异，2 表示观测不完整。单例差异的位置详情写入 stderr。旧的 `--rust-only`、`--compiler` 和默认 TSV 保持原口径。工作流路径过滤不变，仅修改前端源码时可手动轮换。

从根目录运行以下命令。第一项覆盖非法后续输入与权限，第二项包含上述四份源码，第三项使用当前检出的前端库。

```sh
cargo test --locked --offline --manifest-path scripts/loan_kernel/rust/Cargo.toml --test field_reborrow
cargo test --locked --offline --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml --test field_reborrow
python3 -m scripts.loan_kernel.field_reborrow_matrix --frontend
```

### 同一调用中的多次字段重借

上面的 384 份矩阵和 TSV 仍限定两个实参。离线内核的 `Input<N>` 和宿主测试的 `from_source_with_arity::<N>` 允许调用方在编译时指定非零数量，默认输入仍为两个。仅覆盖同一根的直接一级字段和同步普通 Unit 调用。宿主沿用 Phase 2 的绑定，内核先验证全部实参与形参一一对应，再按源码顺序检查。

在这个范围内，成功的借用一直持续到调用返回。每个字段只需记住第一次成功的模式与位置。两次共享读取后申请写借用，L0135 指向第一次读取。中途访问兄弟字段或遭到拒绝都不会覆盖它。缺少写权限时优先报告 L0134。

上面两条 Rust 命令也运行新增测试。内核覆盖四次交错访问与末项无效。宿主用八份三实参父借用源码核对手写预期和前端完整诊断，另用局部所有者的具名排列 `[2, 0, 1]` 区分映射方向。前八份还用上述 `b71aa5d4` 工件逐份静态检查，接受两份，拒绝六份，共六条 L0135、两条 L0134，顺序与各区间一致。这份异型局部排列仅作库对照。

### 在同一份源码上观察字段写回

检出工具提交 `8224f334ed86639a5b2d72d8d559e6ded80468f9`，从仓库根目录运行 `python3 -m scripts.loan_kernel.owned_field_native --compiler /path/to/kovenc`。每组八例覆盖 `val`／`var` 本地根、位置／倒序具名实参，以及读左写右／读右写左。Rust 宿主检查调用点；同一份源文件再由指定编译器执行 `check` 和 `run`。两组有序源码摘要和预期输出固定在[重放测试](../../scripts/tests/test_owned_field_native.py)。

普通对象在被调函数内打印读取字段、写入前的目标字段、写入后的目标字段和再次读取的兄弟字段。第二组对象在作用域退出时由 `deinit` 追加打印 `drop`、`this.left` 和 `this.right`。读左写右的末三行是 `drop / left / written`，反向则是 `drop / written / right`。三个固定工件各 16/16，原生退出 0、stderr 为空，所有输出逐字节吻合。退出时的字段值和析构次数取自实际运行；这 48 次原生运行使用本机固定工件，原型 CI 对这个入口运行单元测试。

这批源码只包含直线正常退出。在三个工件上另跑 #519 的原始 `cleanup-conditional-after-join.ko`，六次 `check`／`run` 都退出 2，仍报 `ownership analysis contains deferred codegen facts`。经 `inout` 父借用再写字段的原生缺口也继续单独记录。

另有一对[同一局部根的两处写入](../../scripts/loan_kernel/differential_cases/owned-field-two-writes.ko)，独立于上面的 16 例。上节宿主测试将同一份源码交给内核和前端，核对调用点。原生复验时将该文件单独复制为临时目录中的 `main.ko`，在该目录运行 `kovenc --message-format=json check main.ko` 和 `kovenc --message-format=json run main.ko`。把唯一的 `&h.left` 改成 `&h.right` 后再运行 `kovenc --message-format=json check main.ko`。

固定工件 `728508a6` 和 `b71aa5d4` 均接受原件，运行退出 0，stderr 为空。按行先打印 `left / middle / right`，写入后打印 `new-left / middle / new-right`。唯一的 `drop` 后再次打印这三个值，中间字段保持不变。反例均退出 1，仅报 L0135。主区间为第二个 `&` 的 `499..500`，起因是首个 `&` 的 `485..486`，所选形参为 `inout a: String` 的 `214..229`。这只验证本地根正常退出，父借用写回与 #519 的缺口仍保留。

### 单文件调用方在分支外建立借用

[分支宿主](../../scripts/loan_kernel/phase2_replay/tests/branch_cases/mod.rs)接受返回普通 Unit、带一个 Boolean 守卫的调用方。借用在单层 `if/else` 前建立。宿主分别把共同前缀、对应分支和共同后缀投影到同一词法作用域末端，并按 then、else 的顺序返回两条路径的判定。任一路径遇到范围外语句，整份输入退出该查询。

交换前缀、两臂和后缀中的读取或移动，得到 256 份源码。固定 v1 工件 `728508a6` 和 `9ffb63d7` 各接受 52 份、拒绝 204 份。每个拒例的首条诊断码、主区间、起因及形参区间均匹配其中一条路径。98 份源码还有后续错误。若两臂都曾移动同一对象，合流处的拒绝可以有相同的主区间和不同的起因。宿主分别保留两条路径的结果。

### 单文件调用方只在一臂起借

[臂内起借宿主测试](../../scripts/loan_kernel/phase2_replay/tests/arm_local_cases/mod.rs)读取一臂首句建立的结果借用。该臂按最后一次读取结束借用。另一臂按各局部的声明身份重放整值消费。两臂都执行完整的合流后缀。若后缀连续两次消费同一来源，两臂分别报告第二次消费，并指回各自路径上的第一次移动。任何一臂或后缀含范围外语句时，整份查询退出。

[234 份组合回归](../../scripts/loan_kernel/phase2_replay/tests/arm_local_cases/matrix.rs)逐一核对起借位置、借用判定和未起借路径上两个局部的结果。固定 `728508a6` 与 `9ffb63d7` 各在静态检查中接受 104 份、拒绝 130 份。每份拒例的首个错误码及三个字节区间均与路径结果吻合，20 份还有后续错误。两份工件运行原始 `caller-arm-local.ko`、仅调用 true、仅调用 false 三个入口时均在原生构建阶段报 `UnsupportedNode`，没有执行产物可用于验证两臂的实际输出。

### 省略 else 时的合流后缀

单层 Boolean `if` 省略 `else` 时，假路径直接执行合流后缀。在分支外起借时，两条路径仍共用外层词法终点。只在 then 臂起借时，假路径仅按实际执行的整值消费更新局部状态。仓内逐路径矩阵覆盖 320 份[分支外起借](../../scripts/loan_kernel/phase2_replay/tests/branch_cases/matrix.rs)和 273 份[臂内起借](../../scripts/loan_kernel/phase2_replay/tests/arm_local_cases/matrix.rs)输入。

其中省略 else 的 103 份源码在三份 P0 工件及 `9ffb63d7` 上均得到 41 份接受、39 份首报 L0135、23 份首报 L0131。62 个首错的三个字节区间均匹配对应路径，另有 16 份源码产生后续错误。四份工件运行从 `caller-arm-local.ko` 去掉 else 的程序，分别调用真、假、真后接假时，依次打印一行 `borrowed`、无输出、一行 `borrowed`。在合流处追加 `consume(source)` 后，四份工件静态检查均通过，原生构建均报 `UnsupportedNode`。

### 调用方分支的三方重放

运行 `python3 -m scripts.loan_kernel.ir1_caller_branches --compiler <kovenc> --rust-replay`。
四份固定输入逐份复制一次，Python 图、固定编译器和 Rust 宿主读取同一快照。
前两者核对整程序结论与拒例位置，Rust 另外核对两臂的来源、借用终点或冲突区间，以及无借用臂各根的去向。
三方模式复用同步调用的 L0135 核对规则，按诊断消息把起借和形参声明分别绑定到源码位置。标签显示次序可变，角色互换计为差异，缺失必要消息或位置计为证据不完整。
三方模式退出 0 表示四例均匹配，1 表示结果齐全但有差异，2 表示输入或证据不完整。
省略 `--rust-replay` 可运行原双向对照。两种入口在前文登记的五份固定工件（`5d979638`、`7c90d95c`、`bff0be0e`、`728508a6`、`9ffb63d7`）上均为一例接受、三例拒绝。
CI 单独运行 Rust 逐臂检查，固定编译器对照需显式提供工件。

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

### 局部完整解构与普通字段移出

[离线根解构](../../crates/lang-frontend-kernel/src/destructure.rs)遵循 [Guide 的局部结构化解构](../guide/11-copyability-layout-construction.md)。源可以是具名 Own 参数、工厂返回值或直接构造的临时值。对于具名参数，完整解构这个值类前，可以先通过单实参调用把整根按值交付一次。解构后允许把根、根的一级字段或某个绑定直接传给按值接收并返回 Unit 的同步调用。所有实参必须显式给出。没有解构的普通字段投影仍走上面的值用途检查。直线入口不展开任意 initializer、分支或被调函数体。下文另有一个分支对照入口。

[单文件宿主](../../scripts/loan_kernel/phase2_replay/tests/field_input/structural.rs)读取 Phase 2 交付的解构身份、模式、实例化类型和绑定符号。字段下标按主构造器声明顺序确定，绑定顺序来自模式。内核先校验整份排列和后续用途，再一次建立所有绑定。Copy 保留源。Consume 要求根仍可用，在 initializer 消费整根，分量沿用入口字段身份。再次交付根或已移走的绑定时，首个 L0131 同时保留本次实参、先前移动和所选形参区间。

成功时只列出本函数的词法资源义务。已经交付的分量按实参求值次序记录，剩余分量按绑定逆序退出。纯移动分量仍检查可用性，立即释放的位置另计。该查询独立于通用 CFG 清理计划。

从仓库根运行以下两组回归。

```sh
cargo test --locked --offline --manifest-path scripts/loan_kernel/rust/Cargo.toml --test destructure --test field_values
cargo test --locked --offline --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml --test fields
```

[源码对照](../../scripts/loan_kernel/phase2_replay/tests/field_cases/structural.rs)使用 macOS arm64 的两份固定工件 `728508a6a9945587526865b741e373752c982a1c` 和 `b71aa5d43a89d1202d57a493e9607b90e40838fa`。两版均接受显式 Own 的正反序完整解构和复制后交付整根。消费后再交付整根、重复交付分量分别报 L0131，普通非复制字段移出报 L0132，三个区间均匹配。缺失、重复、未知绑定分别在进入内核前报 L0118、L0079、L0080。省略 Int 形参的 own 时两版静态检查通过，宿主拒绝该调用模式。

两个同型资源按声明序标记 A、B。对非泛型 Pair，以下四例的 `check`、构建后独立执行和 `run` 在两版均成功。交付例使用空体接收函数，因而能从打印观察交付后的析构。

| 绑定顺序 | 交付 | 退出时剩余义务 | 原生逐行输出 |
|---|---|---|---|
| first, second | 无 | second, first | B、A |
| second, first | 无 | first, second | A、B |
| first, second | first | second | A、B |
| second, first | first | second | A、B |

把同样四例的 Pair 换为 `Pair<Resource, Resource>` 后，离线义务不变。两版静态检查仍通过，构建和运行均在 lowering 报 `UnsupportedNode`，退出 2。另一个直接读取泛型聚合字段的对照去掉了解构也失败。具体节点未定位，泛型原生析构仍缺证据。#518 固定语料与 #519 条件析构各自保持原计数。

再缩小到仅构造的对照。沿用带打印析构的 Resource 和泛型 Pair，在 main 内只执行 `val pair = Pair(Resource("A".clone()), Resource("B".clone()))` 和 `println("leave")`。两版静态检查通过，运行仍在 lowering 失败。显式提供构造类型实参或给 pair 标注类型，结果相同。以下变化分别从该最小输入出发。

| 变化 | 两版原生结果 |
|---|---|
| 只将 Pair 改为两个具体 Resource 字段的非泛型值类 | 依次打印 leave、B、A |
| 只移除 Resource 的析构 | 打印 leave |
| 移除析构，直接解构构造结果，依次交付 first、second 给打印名称的 Own 函数，末行改打印 done | 两种绑定顺序均在 lowering 失败 |

另以 `Pair<Int, Int>` 核对可复制分量。直接构造或从无参工厂返回后按 second、first 绑定，按 first、second 打印均得到 `11 22`。这些对照表明，触发上述资源样例的失败无需读取字段或解构。失败的具体节点仍未定位。

解构后的 `first` 与 `pair.first` 分别检查绑定和源根。宿主复用普通字段投影，核对接收者、字段声明和实例化类型。Copy 根仍可用，所有字段均可复制。Consume 根已移走，读取任一字段均先报 L0131，主区间为成员名，来源为解构右侧。单独交付不可复制字段的 L0132 对照仍要求根可用。绑定的成员和多层投影保持范围外。

上述两版工件对新增五份输入的静态结果一致。复制后混用两种写法并交付整根通过。两个单错例分别读取已消费根的可复制和非复制字段。另两个多错例交换字段读取和绑定重复交付的先后。四例首错的主区间、移动来源及形参区间均匹配。离线查询只返回首错。

解构前交付整根时，宿主只接受一次直接的单实参 Own 调用，按符号核对实参确实是该根。上述两版工件另核对三份静态输入。可复制根在调用和解构后仍能交付两个绑定及整根。消费式解构在初始化表达式处报 L0131，只关联前一次交付的实参。此处没有当前形参，离线结果也不发布绑定交付或析构计划。无论后续是否交付 `first`，两版均只报这一个错误。即使可以预见该错误，超出范围的后缀仍会阻止整份投影。

[工厂返回值解构](../../scripts/loan_kernel/phase2_replay/tests/field_cases/structural/factory.rs)限于无参入口的首条语句。右侧直接调用同文件、有函数体、无泛型形参的零参顶层函数。宿主按已选声明核对 Owned 结果与解构源类型，保留整个调用区间。临时值没有根符号，后续只能交付绑定。离线义务从正常返回开始，不推断工厂必返回、资源如何构造或调用执行次数。

上述两版工件对同源码分别执行 `check` 和 `run`。正反序各有不交付和交付 first 两例，另有同名重载时交付 first 一例。五例均只打印一次 make，最后打印 done。中间输出在不交付时分别为 B、A 和 A、B，交付时均为 take、A、B。第六例重复交付 first，两版均报 L0131，主区间 [365,370)、首次移动 [349,354)、形参 [241,259)。另在 probe 退出前打印 leave，交付 first 的两种绑定顺序下的输出均为 make、take、A、leave、B、done。泛型聚合的原生缺口仍保留。

同一调用内，宿主按实参书写顺序检查移动，按所选形参定位诊断。交付记录止于调用方。两版工件另对五份双实参源码执行 `check` 和 `run`。三个正例均打印一次 make、both，最后打印 done。下表分开列出调用方的交付顺序和被调方的实际析构输出。

| 实参 | 交付 | 析构输出 |
|---|---|---|
| `first, second` | A、B | B、A |
| `right = second, left = first` | B、A | B、A |
| `right = first, left = second` | A、B | A、B |

重复交付的两例均报 L0131。按位置两次传入 second 时，第二个实参关联 right。依次写 `right = first, left = first` 时，第二个实参关联 left。两例均核对主区间、首次移动与形参声明。若有任一实参超出投影范围，即使更早的调用会报错，宿主也拒绝整份输入。

[直接构造后解构](../../scripts/loan_kernel/phase2_replay/tests/field_cases/structural/construction.rs)也限于无参入口首句。外层为值类主构造，实参限 Int 字面量、只接收 Int 字面量的普通类构造（可无参）或上述零参工厂。宿主按 Phase 2 的求值下标找回源码实参，再按字段声明身份和实例化类型核对分量。它按字段保存实参区间，便于把交付和剩余义务追溯到同型实参。内核只处理构造正常完成后的义务，不模拟实参求值或构造中断。

两版工件对下列同源码执行 `check` 和 `run`。工厂 a、b 各打印一次小写标记，返回的资源分别在析构时打印 A、B。表中省略末行 done，交付例均调用打印 take 的接收函数。

| 构造实参 | 绑定顺序 | 交付 | 输出 |
|---|---|---|---|
| `second = b(), first = a()` | first, second | 无 | b、a、B、A |
| `second = b(), first = a()` | second, first | 无 | b、a、A、B |
| `second = b(), first = a()` | second, first | first | b、a、take、A、B |
| `first = b(), second = a()` | second, first | first | b、a、take、B、A |
| `a(), b()` | second, first | first | a、b、take、A、B |

第三行再交付一次 first 时，两版均报 L0131，主区间 [431,436)、首次交付 [415,420)、形参 [282,300)。泛型 Int 双字段重复交付打印 11、22、11、22。混合 Resource 和 Int 时，具体类型重复读取 second 后析构 first，打印 22、22、11。泛型混合例无论显式提供还是推断类型实参，静态检查通过、离线义务相同，原生仍在 lowering 报 `UnsupportedNode`。

### 解构后按分支交付与合流清理

[分支宿主](../../scripts/loan_kernel/phase2_replay/tests/field_input/structural/join.rs)只接收一个 Boolean 守卫。首句直接构造并完整解构两个同型词法资源，随后按该形参分支。两臂和公共后缀各允许零或一次调用，每次显式交付一或两个同型 Own 实参。宿主先投影全部语句，任一处超出范围就拒绝整份输入。

整图从解构正常完成后开始。两个 `Init` 按绑定顺序登记已经持有的分量，位置回指原构造实参。这里没有再次求值、额外的整根实例或可观察的中间状态。两条路径和整图共享 Phase 2 投影，分别计算所有权和退出义务。[同源回归](../../scripts/loan_kernel/phase2_replay/tests/field_cases/structural/join.rs)对照逐路径解构、整图可用性、全部返回轨迹和出口标志。沿用上节的 `fields` 测试命令。

| 真臂交付 first 时 | 真路退出 | 假路退出 | 需要标志的绑定 |
|---|---|---|---|
| 假臂为空 | second | 两者按绑定逆序 | first |
| 假臂交付 second | second | first | first、second |
| 假臂也交付 first | second | second | 无 |
| 假臂为空，合流后交付 second | 无 | first | first |

第一行反序绑定的计划另交 Python IR2 核对。原计划通过，删去真臂交付后的清零动作报 `DOUBLE_DROP`。合流后重复交付时，整图拒绝并定位公共实参。若两条失败路径的先前移动位置不同，只保留各自的路径原因，整图没有唯一来源。

上述两版固定工件另核对 18 份同源码。两种绑定顺序分别组合三种假臂（空、省略、交付 second）和三种后缀（空、交付 first、交付 second）。两版 `check` 和 `run` 各有 8 例报 L0131，主区间、臂内来源和形参均匹配。其余 10 例离线通过，两个命令均退出 2，报告 `ownership analysis contains deferred codegen facts`。没有一例进入原生执行。这 18 例的退出次序仅有离线证据，#519 原件的缺口和 #518 分母保持不变。

公共后缀可以在最后加一条无值 `return`。显式出口定位到关键字，隐式出口沿用最后语句之后的空区间。宿主对照出口标志、两路轨迹和解构义务，并保留共同调用的重复移动拒绝。单独给前述 18 份源码加上这条返回，两版工件各自的 `check` 和 `run` 结果均与修改前相同。

另取反序绑定、显式返回的两个正控，main 依次传 true、false。两版均运行成功。两臂都为空时，每次打印 b、a、A、B。两臂都交付 first 时，每次打印 b、a、take、A、B。两次调用结束后打印 done。这两例在共同出口的持有状态都与分支选择无关，这组解构对照仍缺按分支决定是否析构的原生证据。

#### 单臂提前返回

允许其中一臂以无值 `return` 结束。该臂在返回关键字处单独清理，只有继续臂继承分支后的交付和出口。两臂均提前返回、返回后还有臂内语句或带值返回仍在范围外。两个出口各自知道哪些绑定仍存活，无需条件标志或写入。反序绑定、假臂提前返回、后缀无调用的计划通过 Python IR2，删掉早退出口的析构后报 `LEAK_ON_RETURN`。

固定公共无值返回，再取 16 份同源对照。上述两版工件各自的 `check` 和 `run` 均有 12 例成功、4 例 L0131。成功组覆盖两种绑定顺序、真臂早退、假臂早退及省略假臂，分别有无后缀交付。main 先传 true 再传 false，最后打印 done。24 次成功运行逐字节吻合，每项一行并保留末尾换行。

| 路径 | 每次 probe 的输出 |
|---|---|
| 交付 first 后立即返回 | b、a、take、A、B |
| 另一臂为空，在后缀交付 first | b、a、take、A、B |
| 另一臂为空，后缀无调用 | 正序绑定为 b、a、B、A，反序为 b、a、A、B |

若继续臂也已交付 first，后缀再次交付会报 L0131。两种绑定顺序和两个早退方向均核对主区间、先前移动与形参。即使早退臂交付了同一字段，先前移动也只指向继续臂。这组原生成功证据限于两个独立出口，共同出口的条件析构仍有上面的验证缺口。

#### 同一次调用交付两个绑定

[双实参回归](../../scripts/loan_kernel/phase2_replay/tests/field_cases/structural/join/dual.rs)将每次调用保留为一条 `CallUnit`。图中的实参编号按源码求值顺序排列，逐路径诊断通过 Phase 2 选中的形参取得声明位置。仅一臂交付两个绑定时，两个槽的占用标志在同一语句正常完成后清零。反序绑定的真臂样例通过 Python IR2，删去第二次清零会报 `DOUBLE_DROP`。

固定 `both(own left: Resource, own right: Resource)`，两种绑定顺序各测七份源码。上述两版工件对这 14 份输入的 `check` 和 `run` 分别得到相同分类。

| 每版例数 | 分支及后缀 | 结果 |
|---|---|---|
| 4 | 仅真臂或仅假臂交付两个绑定 | 离线需要两个标志，原生仍因延后事实退出 2 |
| 2 | 真臂按 `right = first, left = second` 交付，假臂按位置传 first、second | 两臂均可运行 |
| 2 | 真臂交付 first 后提前返回，后缀按 `right = second, left = first` 交付 | 两条路径均可运行 |
| 4 | 同次调用重复传 first，或真臂交付 first 后继续到上述后缀 | 各报一处 L0131，指向第二实参及 left 形参 |
| 2 | 真臂交付两个绑定，后缀又交付两者 | 原生依源码顺序报两处 L0131，先 second 后 first。离线逐路径保留首错，整图无唯一先前移动 |

八次成功运行逐字节核对。两臂都调用 both 时，实参求值均先 first 后 second，进入被调方后真臂打印 both、A、B，假臂打印 both、B、A。提前返回组的真臂打印 take、A、B，假臂打印 both、B、A。各次 probe 开头仍打印 b、a，main 最后打印 done，每项一行。被调方的打印和析构顺序取自原生观察，图上的交付轨迹只说明调用方何时移交各资源。

#### 从交付追到简单被调方的退出

[可选对照](../../scripts/loan_kernel/phase2_replay/tests/field_input/structural/join/sink.rs)从同一轮 Phase 2 取得实际选中的同文件顶层函数。只支持非泛型 Unit 块，函数体为空或仅含编译器绑定的字符串字面量 `println`。沿每条正常返回路径，把同一步、同一语句的全部交付按形参符号归位。每次调用只记录一次函数体的打印位置，然后按形参声明逆序记录析构。每项析构回指原构造实参，被调方退出另附形参位置。调用方剩余资源仍按绑定逆序退出。

[回归](../../scripts/loan_kernel/phase2_replay/tests/field_cases/structural/join/dual/sink.rs)覆盖重载选择、连续调用、空体、多次打印、早退和两种绑定顺序。任一选中函数体超出范围或整图有所有权错误，就不交付任何路径。普通交付入口仍只要求调用合同。

沿用上面的 14 份源码及两版工件记录。6 份拒例均无轨迹，4 份延后例只有离线轨迹。其余 4 份按样例中的固定打印补上构造顺序 b、a、析构标签 A、B 和入口末行 done，与已有 8 次成功运行逐字节相同。这一步只核对解构后的打印位置与资源身份，工厂、析构体和入口的通用输出推导仍在范围外。

#### 从单文件入口核对解构后的完整输出

[入口投影](../../scripts/loan_kernel/phase2_replay/tests/field_input/structural/join/output.rs)在同一份 Phase 2 快照中选择用户文件的目标函数和实际入口。它返回按执行次序排列的原字符串字面量区间，包含引号，保留转义。同一位置可以多次出现，同文的不同位置也不能合并。

- 两个构造实参按源码求值顺序各调用一次零参工厂。工厂可以先打印若干字面量，最后直接返回资源构造。唯一的位置实参限字符串字面量或其一次内建 `String.clone`，通过已解析的操作身份核对。
- 资源须只有一个不可变 String 字段，析构体只打印通过 `this` 读取的该字段。用构造实参位置关联标签，沿上一节的退出轨迹取回对应的原字面量。
- 单文件 Unit 入口只允许直接打印和用布尔字面量调用目标，均使用位置实参。两臂必须先通过完整核验。入口可重复、倒序或完全不调用目标。额外副作用、间接返回或无法核实的调用会使整份输出不可用，普通所有权投影仍可独立执行。

[回归](../../scripts/loan_kernel/phase2_replay/tests/field_cases/structural/join/dual/output.rs)同时检查执行次序和原始字节位置。除复用前述 14 份源码外，另对以下三份输入执行两版工件的 `check` 和 `run`，12 条命令全部成功。

| 输入 SHA-256 前缀 | 核对点 |
|---|---|
| `80a5df03d12b` | 只交换具名构造实参，工厂打印随之交换，退出身份不变 |
| `bcb6563e4562` | 反序绑定，两处调用同一工厂，每次打印和析构都保留 |
| `8f0ea450e35a` | 工厂改名，一处无打印、另一处连印两次。入口依次选择假、真、真，中间另有同文打印。标签含中文、空格和转义换行 |

用 [打印见证示例](../../scripts/loan_kernel/phase2_replay/examples/scoped_print_witness.rs) 的 `--destructure-main` 从入口读取全部调用。示例把原字面量按执行次序写入只含打印的程序，转义交给同版编译器处理。以下命令在仓库根目录执行，`KOVENC` 指向要对照的固定编译器。所用[样例](../../scripts/loan_kernel/differential_cases/cleanup-destructured-main.ko)对应表中最后一行。

```sh
set -eu
dir=$(mktemp -d)
source_file=scripts/loan_kernel/differential_cases/cleanup-destructured-main.ko
cargo run --quiet --locked --offline --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml \
  --example scoped_print_witness -- "$source_file" probe --destructure-main > "$dir/witness.ko"
"$KOVENC" run "$source_file" > "$dir/original.stdout"
"$KOVENC" run "$dir/witness.ko" > "$dir/witness.stdout"
cmp "$dir/original.stdout" "$dir/witness.stdout"
```

复用 17 份原件在 `728508a6a9945587526865b741e373752c982a1c` 和 `b71aa5d43a89d1202d57a493e9607b90e40838fa` 的记录。11 份生成见证，按内容去重得到 9 份，两版共运行 18 次，均退出 0 且标准错误为空。

- 7 份原件可运行，两版共 14 组标准输出逐字节相同。
- 4 份原件仍因延后事实退出 2。见证只能展示离线预测，原生析构顺序仍待核对。
- 6 份移动拒例均未生成程序，首个移动错误区间与原件首条 L0131 相同。原件可另报第二处错误。

相同标签的打印结果本身不能区分资源身份，身份另由区间和路径回归核对。#518 和 #519 的验收范围保持不变。

### 跨文件 Shared 返回的 v1 静态基线

[双文件项目](../../scripts/loan_kernel/differential_cases/wrapper-origin-project/project.toml)将 `Holder` 和 `leaf` 放在 `lib` 包，`app.nameOf` 显式导入两者。从项目副本的根目录运行 `"$KOVENC" --message-format=json check --project project.toml`。每个反例从干净副本只改表中一处。区间均为所在文件内的半开字节区间。

| 输入 | 退出码 | 主诊断 | 声明来源标签 |
|---|---:|---|---|
| 原样，两个分支均返回 `leaf(second, source)` | 0 | 无输出 | — |
| 仅将包装函数最后一行的调用改为 `leaf(source, second)` | 1 | L0162，`src/app/Wrap.ko` 204..224 | 同文件 64..70，即 `source` |
| 仅将叶函数体的 `selected.name` 改为 `spare.name` | 1 | L0162，`src/lib/Leaf.ko` 131..141 | 同文件 82..90，即 `selected` |

再把两个源文件分别改名为 `src/app/Same.ko` 和 `src/lib/Same.ko`，在各自干净副本重放三例。负例各产生一条诊断，主位置和标签均指向对应包内的完整相对路径，字节区间与表中一致。使用 P0 记录的三份编译器工件（SHA-256 前缀依次为 `4b907093`、`f277132a`、`f581b8de`），每份六次，共 18 次项目静态检查。

离线 Rust 查询 `return_origin::check_units` 接受两份源码长度和已解析的声明、实参绑定及返回位置。它按所属文件验证每个区间。错叶函数时主区间与来源标签属于 leaf，错实参时两者属于 wrapper。宿主负责把这两个角色映射到文件身份，并确保字段声明来自 leaf 文件。原单文件入口仍为后续调用方查询交付借用证明。 双文件调用方可用 `prove_units` 取得绑定到同一份已校验输入的证明，再用 `caller::check_in_wrapper` 验证与 wrapper 同文件的调用方事件及消费形参。叶函数字段位置属于 leaf，调用方的位置均以 wrapper 长度为界。原 `check_units` 继续提供仅判定的入口。

单文件与双文件的返回来源查询先核对整张叶函数字段表。这里允许多行完全相同的声明，证明仍引用选中的原始下标。同一声明在不同实例化下可以有不同类型，稳定性必须一致。同一实例化的类型矛盾、稳定性冲突或声明区间部分重叠都返回 `Invalid`。单独返回不稳定字段仍为 `Unsupported`。这些反例使用手工输入，当前源码宿主只交付所选字段一行。字段交付与重借仍要求每个实例化声明的下标唯一。

在仓库根目录运行 `cargo test --locked --offline --manifest-path scripts/loan_kernel/rust/Cargo.toml --test cross_unit_origins`。测试手工提供双文件项目的类型与绑定事实，核对上述正反例、两文件中的相同数字区间，以及在另一文件长度内有效的越界区间。从真实双文件源码产生同一查询的命令为 `cargo test --locked --offline --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml --test origins project_`。离线宿主读取调用方传入的 `src/` 下两份 `.ko` 字节文本和项目相对路径，在同一份名称与基础类型快照中选择函数。按每个声明的源码单元读取 AST、已解析的调用目标和形参与实参绑定，并将诊断中的文件角色映射回完整相对路径。该切片要求字段与叶函数在同一文件。清单读取和文件系统发现由提供输入的一侧完成。

在上述三种语义输入上，分别变化文件名布局、是否改名并加入中文注释、是否用反序具名实参，共得到 24 个项目。三份 P0 编译器各运行 24 次静态检查。每次用相同源码按两种文件顺序投影，144 次对照的判定、文件路径、主区间与声明区间均一致。

固定宿主提交 `2d04b0aecdaf6d57ae87b2a974a6625b1d30d09e`，用上述 `replay_phase2_baseline.sh` 分别载入前端提交 `bff0be0eef54f5d18b2581f1d2ee5301ee609570` 和 `5332497758fc8837760ee8a96ae14bc1574d9d99`。两次均通过字段 9 项、来源 18 项，零跳过。

### 跨文件返回借用在调用方的最后使用

在双文件项目的临时副本用 [Caller.ko](../../scripts/loan_kernel/differential_cases/wrapper-origin-project/Caller.ko) 替换 `src/app/Wrap.ko`，运行 `"$KOVENC" --message-format=json check --project project.toml`。叶函数与字段在 `lib`，表达式体包装函数、零参调用方和 Own 消费函数在 `app`。基线在最后一次 `println(view)` 前移动无关对象，随后移动实际来源，静态检查接受。只交换两次 `consume` 的实参就得到 L0135，主位置指向过早的移动，两个标签分别指向初始化调用的实际来源和所选 Own 形参。

离线宿主从同一快照取得这些绑定和全部直线语句，将双文件来源证明交给调用方查询。逆序具名实参仍按所选形参决定来源。该双文件布局下，消费函数必须和调用方同在 wrapper 文件内。其他文件的形参区间不能当作本文件位置。仓库根目录运行 `cargo test --locked --offline --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml --test origins project_caller_cases`。

在两个包都使用 `Same.ko` 的布局下，更换来源对象、实参顺序写法以及用途（正常最后使用、提前移动、未使用、重复读取），共 16 个项目。三份固定编译器各接受 12 例、拒绝 4 例。宿主按两种文件顺序重放，96 次的接受或拒绝均与 v1 一致。12 次 v1 拒绝均核对三个区间的完整文件路径与字节坐标。成功例的结束位置另外对照源码中的最后一次读取语句末端，未读取时对照初始化语句末端。 三份编译器另执行了全部 36 个接受项目。未使用时 stdout 为空，使用一次或两次时分别输出一行或两行所选对象的字段值，全部退出 0，stderr 为空。

### 调用方独占第三个文件

同一项目中，leaf、wrapper 和调用方分别放在 `src/lib/Same.ko`、`src/app/Same.ko` 和 `src/client/Same.ko`。沿用上节项目清单和 leaf，将 `Caller.ko` 从消费函数声明起移到 client。完整拼接方式及含多字节注释的输入见[项目回归](../../scripts/loan_kernel/phase2_replay/tests/project_caller_cases/mod.rs)。变换四份程序的文件加载顺序，共 24 次宿主重放。用上节的 `project_caller_cases` 命令可复验。

宿主在同一份 Phase 2 快照中按路径和声明身份选择函数。内核的 `caller::check_in_caller_file` 复用已验证的返回来源，单独按调用方文件长度检查实参、消费形参和所有事件。字段声明仍属于 leaf。长度检查不能识别文件，宿主还须拒绝同签名的错误调用目标和来自另一文件的消费形参。这里只覆盖同一编译单元内的直线调用。

在 macOS arm64 上用 `728508a6a9945587526865b741e373752c982a1c` 和 `b71aa5d43a89d1202d57a493e9607b90e40838fa` 的工件分别执行四个项目的 `check --project project.toml` 和 `run --project project.toml --entry client.main`。两版结果一致。最后读取后再消费来源时，位置调用输出 `first`，逆序具名调用输出 `other`。对应的借用结束位置 272 和 290 由宿主与源码核对，CLI 未提供该内部位置。提前消费时两个命令均在编译期以 L0135 拒绝。三个区间均属于 client 文件，按字节计，右端不含。

| 提前消费 | 主区间 | 借用来源 | 消费形参 |
|---|---|---|---|
| 位置实参 | `248..253` | `222..227` | `82..98` |
| 逆序具名实参 | `266..271` | `247..252` | `82..98` |

### 双出口包装函数的调用方借用

用同一项目中 `src/app/Wrap.ko` 的双出口 `nameOf` 替换 `Caller.ko` 中的表达式体版本，在调用处传入字面量 `true` 或 `false`。宿主先验证两个返回出口均借用约定的来源，再按 Phase 2 选中的形参绑定调用方对象。未选出口返回另一对象仍会使来源证明失败。调用表达式（例如有打印副作用的 `decide()`）超出本切片。运行[跨文件返回借用](#跨文件返回借用在调用方的最后使用)中的 `project_caller_cases` 命令可复验这些边界。

交换两个来源对象，组合位置调用和六种具名顺序、两个布尔值、最后使用前后两种移动时机，共 56 个项目。三份固定 `kovenc` 各接受 28 例、以 L0135 拒绝 28 例。宿主把同名源文件按正逆两种顺序载入，336 次重放均与 v1 静态判定一致。拒例逐一核对移动、借用来源和所选形参的文件路径及字节区间，正例的结束位置另与源码最后一次读取核对。条件包装函数的原生运行缺口和 #519 的条件析构各自保留原记录。

### 双文件包装与调用方分支的组合

若调用方先调用上述双出口包装函数建立借用，再由自己的 Boolean 形参进入一个显式 `if/else`，项目宿主可按 then、else 顺序分别返回结果。两条路径均重放分支前及合流后的语句，使用包装函数所在文件的长度校验区间，外层借用的结束点为调用方块的闭括号。一臂已经出现合法的冲突时，另一臂中超出范围的语句仍会阻止发布部分结果。臂内才建立借用的项目不在此入口范围。定向回归可运行 `cargo test --locked --offline --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml --test origins project_caller_cases::branches`。

将已有 caller 分支语料接到双文件包装上，分别在左臂、右臂或共同后缀移动借用来源，并以仅移动无关对象作为正例。交换两个 owner，组合两种布尔字面量及位置或逆序具名调用，共 32 个项目。四份固定 v1 工件各接受 8 例、以 L0135 拒绝 24 例，三处诊断区间均指向正确文件及字节。宿主按两种同名文件顺序读取，64 次查询的 128 条路径均对齐各自的结束位置或冲突锚点。v1 只报告项目级结果，逐臂预期另按各自执行的源码语句核对。

用 `728508a6` 工件运行八个静态接受项目，每个项目对照三处源码：包装函数为条件双出口或表达式体 `= leaf(second, source)`；调用方在两个臂各读一次或改为一次直线读取；`consume(own h: Holder)` 的函数体为 `println(h.name)`、`println("taken")` 或空体。保留从 `main` 发出的 `probe(true)`、`probe(false)` 两次调用。在该临时项目运行 `"$KOVENC" check --project project.toml` 后运行 `"$KOVENC" run --project project.toml --entry app.main`。96 次静态检查均通过。

| 包装函数 | 消费函数打印字段 | 消费函数打印字面量 | 消费函数为空 |
|---|---|---|---|
| 条件双出口 | 16 次退出 1 | 16 次退出 1 | 16 次退出 1 |
| 表达式体 | 16 次退出 1 | 16 次退出 0 | 16 次退出 0 |

64 次失败均无 stdout，报告 `frontend lowering failed with UnsupportedNode`，失败节点尚未定位。32 次成功均打印了两次所选来源的字段值，打印字面量的消费函数还在每次读取之后输出 `taken`。这些输出验证借用读取的值，消费对象的析构次序仍需单独观测。在历史三份工件上各抽取一个使用逆序具名实参且选择第二个局部对象的项目，全部十二种组合与上表一致。本节迁到主干后只重跑了宿主定向回归，固定工件的静态与原生对照未在迁移后的宿主上重跑。

### 一层 Shared 包装的原生对照

以 [last-use 正例](../../scripts/loan_kernel/differential_cases/wrapper-origin-last-use.ko) 为输入，两份 P0 固定编译器都接受静态检查。原样运行均退出 2，stdout 为空，报 `frontend lowering failed with UnsupportedNode`。保留同样的 owner 构造、两次消费和字段打印，即使去掉借用返回函数、将 `println(view)` 改为直接读取字段，仍可观察到相同的工具错误。仅凭这条错误不能定位失败的 lowering 节点。

[原生重放入口](../../scripts/tests/test_ir1_wrapper_origins.py)在临时目录把 `consume` 的函数体从打印 `h.name` 改为打印固定的 `"taken"`。对照保留一层 wrapper、稳定字段、显式结果绑定，以及最后使用前后各一次整值交付。交换 wrapper 两个 caller 实参时，同时调整两次消费的 owner。两份固定编译器和离线判定分别重放两种顺序，四次原生运行均退出 0、stderr 为空，标准输出逐字节吻合。

| wrapper 实参 | 使用前、后消费的 owner | 原生输出顺序 |
|---|---|---|
| `source, other` | `other`、`source` | taken → borrowed → taken |
| `other, source` | `source`、`other` | taken → other → taken |

从仓库根目录运行 `python3 -m scripts.tests.test_ir1_wrapper_origins --compiler <kovenc>`。这两次成功取证单独计数。原样例的工具错误继续保留；这里的运行结果只覆盖使用固定标记的消费函数。

本轮本地验收在 macOS arm64 上通过 Rust 25 项单元测试、5 项宿主集成测试、rustfmt 和全 target Clippy。专用工作流列出的 Python 39 组测试在 3.9.6 和 3.12.13 上各通过 360 项，均无跳过。以上为本地结果。

### 跨文件返回借用的原生观察

在[双文件项目](../../scripts/loan_kernel/differential_cases/wrapper-origin-project/project.toml)的临时副本根目录运行以下命令。`Observe.ko` 放在源根之外，追加到包装函数所在文件后，项目仍只有两个源码单元。两个入口以相同顺序构造保存 `"first"` 和 `"second"` 的对象，固定布尔值为 `true`，只交换传给观察函数的两个对象实参。观察函数先消费无关对象，打印借用结果，再消费来源对象。

```sh
cat Observe.ko >> src/app/Wrap.ko
"$KOVENC" check --project project.toml
"$KOVENC" run --project project.toml --entry app.observeFirst
"$KOVENC" run --project project.toml --entry app.observeSecond
```

先保留原有 `nameOf` 的两个返回出口。再在相同副本上仅将 `nameOf` 的整个块函数体替换为 `= leaf(second, source)`，保留三个形参和调用点，重跑后三条命令。P0 三份固定编译器的观测一致。

| 包装函数体 | 静态检查 | 两个入口分别执行的结果 |
|---|---|---|
| 带条件的两个返回出口 | 退出 0、无输出 | 均在构建阶段退出 1，stdout 为空，报告 `frontend lowering failed with UnsupportedNode`。 |
| 直接返回叶函数的借用 | 退出 0、无输出 | 均退出 0，stderr 为空。第一个入口依次输出 `taken`、`first`、`taken`，第二个入口中间一行为 `second`。每行以 LF 结束。 |

这个对照覆盖表达式体的跨包原生返回。带条件的包装函数仍缺原生运行证据。[观察入口源码](../../scripts/loan_kernel/differential_cases/wrapper-origin-project/Observe.ko)

## 普通可变资源槽的覆盖赋值对照

[原生样例](../../scripts/loan_kernel/differential_cases/cleanup-live-replacement.ko)区分三个正常执行路径。覆盖活槽时，右值工厂先打印 `evaluate fresh`，旧实例随后在 `join` 前析构。跳过赋值时，旧实例保留到共同出口，在后声明的 `sibling` 之后析构。第三条路径的右值把目标旧实例交给 Own 参数，旧实例在 `consume` 与 `handoff finished` 之间析构一次，出口只回收 sibling 和替代实例。[Guide 的赋值与析构规则](../guide/10-ownership-borrowing-drop.md)

上文 P0 记录的两份 macOS arm64 编译器均按二进制 SHA-256 核实。两者执行 `kovenc check` 均静默退出 0，执行 `kovenc run` 均退出 0，stderr 为空，stdout 逐字节匹配[17 行预期](../../scripts/loan_kernel/differential_cases/cleanup-live-replacement.stdout)。在临时目录复制样例后可用以下命令重放，其中 `kovenc` 指向对应的固定工件。

```sh
kovenc check cleanup-live-replacement.ko &&
  kovenc run cleanup-live-replacement.ko > actual.stdout &&
  diff -u cleanup-live-replacement.stdout actual.stdout
```

这组记录独立于 #518 的十例分母。它验证上述具体函数的正常返回；原始条件消费样例的原生缺口仍见 #519。

## 直线图中每次拒绝的来源

`ownership::linear_diagnostics(&input)` 只接收以 Return 结束的单块图。它沿用整值和同步借用检查，按语句及实参求值顺序保留每次拒绝、语句下标和原始区间。两条语句即使区间相同也分别报告。结构或存储检查失败时整次查询失败。

槽不可用时，`prior_move` 指向最近一次成功交付当前实例的操作数。重新持值或重新开放存储会清除旧来源。失败的交付不会覆盖先前来源。同次调用的借用冲突仍用 `conflict` 标记先前借用。逐条查询跳过被拒实参的效果，继续检查同次调用中的后续实参。冲突的交付保留原值，失败的借用不进入活跃集合；因此之后若对这个仍持值的槽再次 `Init` 或移入，逐条查询会因存储合同返回 `Invalid`，而图查询仍在首个冲突处报告。整根独占借用先检查值是否可用，再检查绑定是否可变，最后检查活跃借用。已交付的不可变根仍能追溯到先前交付。图传播和首错查询维持既有优先级及恢复，两种查询可能给出不同结果。

在直线图中，只有成功的 `BindOwn` 才能成为实参的消费来源。绑定失败时保留实参原有来源，形参按被调体的入口条件恢复为可用。

运行 `cargo test --locked --offline --manifest-path scripts/loan_kernel/rust/Cargo.toml --test replay prior_move::linear`。下文的首错和全图唯一来源查询各自保持原口径。

### 两次字段调用的逐条前端对照

[宿主测试](../../scripts/loan_kernel/phase2_replay/tests/whole_calls/fields.rs)从同一文本独立运行前端所有权检查。按顺序核对数量、严重级别、代码、主区间和每个标签的角色、文件及字节区间。字段读取失败时，内核保留整个实参，宿主用该次访问的成员名与前端比较。调用必须带所选形参标签，返回必须没有这个标签。

| 输入 | 接受 | 单条 L0131 | 两条 L0131 |
|---|---:|---:|---:|
| 两个根，枚举首次交付、回填、再次交付、返回各选哪一个 | 4 | 6 | 6 |
| 上述组合中第二次字段读取和返回均失败的四例，加空析构 | 0 | 0 | 4 |

四份空析构文本中，两份返回追溯首次交付，另两份追溯第二次交付。固定编译器 `b71aa5d4` 的四次静态检查也给出相同区间。普通组旧命令行记录只保留主区间和先前移动，形参由这里的前端库测试逐条核对。

另核对两份冲突文本。在借用字段的同次调用交付同根，随后返回该根，逐条查询和前端均只报 L0135。若中间另一次调用成功交付该根，返回再报 L0131 并指向第二次交付。运行 `cargo test --locked --offline --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml --test whole_calls fields::`。这些静态对照不扩大 #518 分母，#519 原生缺口仍保留。

## Rust 回边上的整值可用性

`ownership::check_flow(Input)` 复用结构与类型能力校验，在允许回边的 CFG 上检查整值操作和直接同步调用。工作列表区分尚不可达的块与入口的全空状态。前驱状态在槽上有分歧时记为“可能持有”，直到所有可达入口稳定后，再检查覆盖、不可用访问及借用冲突。没有可达 Return 的循环也检查其可达操作。成功结果只证明本档位的可用性，循环析构仍需动态资源身份证据。`plan`、`plan_path` 和 `uniform_returns` 通过无环入口 `graph::validate → ownership::analyze → Checked` 取得清理资格。含回边的有限轨迹使用下节的独立入口。

#518 的六份整值 `.lk` 语料把 `Resource` 声明为不可复制、可立即释放。运行 `python3 -B -m scripts.loan_kernel.rust.tests.pure_move_flow_replay`，从实际构图产物投影 Rust 输入，保留原始字节区间、Move/Transfer、显式存储寿命和回边。可用性和轨迹入口都检查 `PureMoveOnly` 与 `LexicalResource`。除 `dag_flags`、`flow_flags` 另列[立即释放](#纯移动槽的立即释放)外，返回清理计划仍要求所有局部均为词法资源。直线、条件合流和循环回边各有一例接受、一例拒绝。三个接受图共重放五条正常返回路径，包括循环零轮和两轮，词法事件均为空。三个拒绝均指向 original，本次失败的 `.lk` 区间依次为 `124..137`、`179..192`、`180..193`。四份固定 v1 工件对配对 `.ko` 的 24 次静态观测一致。先前移动位置须单独验证。 [六图重放](../../scripts/loan_kernel/rust/tests/pure_move_flow_replay.py)

在同一组六图上，`ownership::unique_prior_move(&input)` 独立核对先前消费点。三个接受例均返回 `None`；三个拒绝的“先前移动 → 本次失败”分别是 `99..112 → 124..137`、`148..161 → 179..192`、`180..193 → 180..193`。循环两轮执行同一语句可以产生相同字节区间。先按收敛的可达入口确认只有一个失败操作，再沿该根的合法执行前缀追踪来源。任一块至多处理持值、一个已知的消费点、没有唯一来源三种入口。不同的失败操作即使共享一个区间，也报告 `None`。重新初始化后可建立新来源。这个结果补充 #518 的主诊断；清理资格仍由原入口判断。 [查询实现](../../crates/lang-frontend-kernel/src/ownership/prior_move.rs) · [正反例](../../scripts/loan_kernel/rust/tests/prior_move/mod.rs)

同一组六份原始 `.ko` 现在也能从单文件 Phase 2 快照重放。宿主按已解析的声明区分同名局部，按花括号范围关闭分支或循环体内的存储。直线、分支、回边的三个接受例通过。三个拒例的「先前移动 → 本次失败」字节区间依次是 `103..111 → 123..131`、`168..176 → 194..202`、`200..208 → 200..208`。四个固定 v1 工件各执行六个原例和三个变体，同名遮蔽、多字节前缀和第二失败点均与预期一致。20 次有限路径原生运行核对了返回对象的 id，循环仅执行 guard 为 false 的路径。#518 的十例分母与 #519 的析构证据分别登记。[源码投影](../../scripts/loan_kernel/phase2_replay/tests/whole_call_input/moves.rs) · [回归断言](../../scripts/loan_kernel/phase2_replay/tests/whole_calls/moves.rs)

复验宿主时执行 `bash scripts/loan_kernel/replay_phase2_baseline.sh a5c0acf6944bec3f09b75297e95e34bae43dad3e <前端提交>`。依次使用 `bff0be0eef54f5d18b2581f1d2ee5301ee609570`、`728508a6a9945587526865b741e373752c982a1c`、`0f4f642ac8ec702af4e371ea91a38713b6ba46c7`，每个前端的 60 项宿主测试均通过，包含本节的六份源码。

对于直接同步的整值 Unit 调用，查询按已校验的实参顺序追踪成功的 Own 交付。将 #518 的 `move-after-shared-call.ko` 改为 `return unrelated`，Phase 2 宿主与 #593、#600 的固定编译器均把本次移动定位到 `231..240`，先前交付定位到调用内的实参 `209..218`。原样正例无先前错误位置。同一调用内先后两次交付同一根时，第二次失败，原因指向第一次交付。若两条分支分别在不同站点交付，合流处再次移动时，内核返回无唯一来源。两份固定 v1 工件在这个变体中都选取了其中一臂作为诊断标签。

另以两个可变的 `Resource` 根生成 72 份直线源码。二元调用的两个形参分别从 Shared、Inout、Own 中选择，两个实参和返回值分别从两根中选择。按相同源码位置构造 Rust 中立图的整值 `CallUnit`。在 `7650f93b` 上，查询仅为 14 个移动不可用例返回唯一来源。扩展到借用不可用后，同一调用先交付再借用同根的四例也能定位交付实参。主诊断不变。[宿主回归](../../scripts/loan_kernel/phase2_replay/tests/whole_calls.rs)

固定编译器 `9ffb63d7`、`11b3ad55` 各静态检查 72 例。28 例接受，18 例单报 L0131 且先前移动标签与查询逐字节匹配，20 例单报 L0135，6 例双报 L0131。仅 18 个单报 L0131 的例子有唯一来源。Inout 新增两例的内核主区间含 `&`，编译器定位到根名。

在 `move-after-field-borrow-call.ko` 的调用前加入 `val saved = original`，改为返回 `saved`。两份编译器均在字段名 `228..230` 报 L0131，先前移动在 `198..206`。中立图的 LOAN_UNAVAILABLE 覆盖字段表达式 `219..230`，查询指向同一先前移动。改回返回 `original` 后还有第二次失败，查询返回 `None`。

在以下 `CallSharedFieldOwn` 对照中，第一个实参共享借用单层字段，第二个实参交付整根。将 #518 的 `move-after-field-borrow-call.ko` 改为返回已交付的 `unrelated` 时，查询指向第二个实参 `207..216`，本次失败在 `229..238`。字段名在 `id` 与 `tag` 之间变化，借用、交付和返回分别选取两个根之一，共 16 份源码。#593 和 #600 的固定编译器各接受 4 例、拒绝 12 例，其中 4 例 L0131 报告先前交付整根的位置，8 例 L0135 报告同根借用冲突。另用 #605 的源码宿主投影同一批输入，4 个 L0131 的来源区间逐例一致，其余 12 例均无唯一移动来源。字段写回及字段本身的移动继续按各自的规则验证。[整根交付回归](../../scripts/loan_kernel/rust/tests/shared_field_own.rs)

同一可变根接受新构造值（`ReplaceFresh`）后，先前移动查询从新值继续追踪。给另一根赋值时，原根的消费位置仍然有效。合流处若只有一路消费，则报告这一路的消费实参；若两路在不同位置消费，则返回 `None`。四对源码各用末尾再消费一次构造反例，并逐个检查主区间和先前消费区间。[源码回归](../../scripts/loan_kernel/phase2_replay/tests/source_cleanup.rs)

固定编译器 `5d979638`、`728508a6`、`7c90d95c` 各重放上述八份源码。四个反例均报 L0131，三个有唯一原因的反例均命中内核指出的实参。两臂消费点不同的一例，编译器标出其中一个。四个正例中，替换其他根、替换后在臂内消费两例原生输出分别为 73、81 字节；合流后共同替换和仅在一臂恢复持值两例均因待补全的 codegen facts 退出 2。

对整值槽赋值（`ReplaceFrom`），异根移交的消费点是 RHS 的已验证字节区间；RHS 不可用时保留目标旧值，持值槽的自赋值保留原实例。源与目标均为 `Maybe` 时，查询复用可用性检查的具体入口遍历，每个不同的（块、入口状态）按局部槽数计费，超过 4096 槽返回 `Unsupported`。相同失败实参可从多个入口到达；不同失败语句即使共享源码区间也返回 `None`。

合流前分别构造两种状态。第一组两槽互补，第二组两槽在同一臂移空。合流后都尝试把源赋给目标，再分别打印、消费目标或消费源。六例首错均在赋值 RHS。仅打印时，两组都能唯一定位先前移交。继续消费源时，两组都有多个失败操作。继续消费目标时，互补组的重试要么成功，要么保留已有目标，因此只有 RHS 失败；同臂移空组还可能读到空目标。固定编译器 `9ffb63d7` 和 `11b3ad55` 对两组都分别报告 1、2、2 条 L0131，互补组多出的目标诊断单列为错误恢复差异。[赋值源码回归](../../scripts/loan_kernel/phase2_replay/tests/source_cleanup/slot_assignment.rs)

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

轨迹只记录词法资源的实例。纯移动槽仍参与整图可用性、借用和存储开闭检查。通过检查后，纯移动槽的构造、移交、覆盖和离域均不产生资源事件。混合调用保留原始实参编号。全纯移动的合法返回路径有一条空轨迹，伪造的析构会使核验失败。单路径查询和 `all_returns` 共用这条规则。不透明 Inout 即使只涉及纯移动槽，也保留原有的路径限制。[混合调用与路径](../../crates/lang-frontend-kernel/tests/finite_trace.rs)和[两种字段根](../../scripts/loan_kernel/rust/tests/shared_field_own.rs)覆盖这一区分。

在同一输入上重放多条有限轨迹，可先用 `cleanup::trace::Replay::new(&input)` 检查整图。返回值借用这份输入；每次 `replay(path)` 或 `verify(path, candidate)` 都重新检查完整路径、处理所选调用效果并从头计数动态实例。一次性入口继续自行校验整图。

以下历史测量固定在引入显式存储寿命之前的提交 `dbccf492ff57b27cbf60e8b3fdf0ae2c158d3b7b`。以本节 `trace_handoffs` 的 0、1、2 轮三条路径为一组，每组的复用计时包含一次整图检查。macOS arm64 release 构建的七个独立进程交替测试两种入口，先核对完整事件，再计时。原 4 块图每组的中位耗时由 3.906 µs 降至 1.904 µs（每进程 30,000 组）；加入 513 个可达且这三条路径均未经过的块后，由 164.826 µs 降至 57.357 µs（每进程 500 组）。每次具体重放仍分配自己的块访问计数表。

`cleanup::trace::replay` 先验证整个 CFG 的所有权，再核对选定的有限入口至 Return 块序列。每个实例以初始化块、语句序号和该处在轨迹上第几次执行标识。Transfer 保留实例并更新持有槽；Move 和 Own 记录对外交付，Own 还保留实参序号。返回处为仍持有的实例按 owner 逆声明序记录本地清理义务。`trace::verify` 核对候选事件的次数、实例、持有槽、轨迹步、语句、实参和顺序。所经 Inout 的替换效果继续单独报告范围外。

[原生样例](../../scripts/loan_kernel/differential_cases/loop-resource-handoffs.ko)每轮构造一个带编号资源，转移后交给 Own 参数；另一个编号 0 的资源留在调用方。已知的 sink 打印接收编号，资源析构打印释放编号，调用方恢复执行后打印 back。按 0、1、2 轮运行时，两份固定编译器各自以状态 0 结束，24 行标准输出逐字节相同。每轮交付的实例在 back 之前析构，调用方持有的资源在 exit 之后析构。这项析构时机证据属于该 sink 的实际执行。循环体内具名局部的本地析构由下一节单独验证。

从独立 Rust package 目录运行下列命令，可重放同一组轨迹并与已冻结的原生观测逐字节比较。重新采集时，将样例复制至临时目录，用对应完整提交和二进制 SHA-256 已核实的 `kovenc run loop-resource-handoffs.ko` 获取标准输出。

```sh
cargo run --quiet --locked --offline --example trace_handoffs |
  diff -u ../differential_cases/loop-resource-handoffs.stdout -
```

[故障测试](../../crates/lang-frontend-kernel/tests/finite_trace.rs)覆盖跨轮转移、错轮身份、错 owner、遗漏、重复、同次调用的多个 Own 实参和空路径错误优先级。独立解释器另核对了 511 条分支轨迹和 8,705 个动态实例。指定轨迹的结论只覆盖本次执行路径。

### 纯移动槽的立即释放

`cleanup::dag_flags` 接受纯移动槽与词法资源混合的无环图。两类槽一起检查可用性、借用和存储开闭，再按同一程序点汇总占用。纯移动槽的返回、覆盖和离域释放列在 `immediate` 中，不进入词法动作的逆声明序。两类槽共用占用标志：条件持有的纯移动槽同样需要标志，确定为空的槽没有动作。带回边的 `flow_flags` 以同样方式分列。依赖 `graph::validate` 的计划查询没有立即释放的表示，仍拒绝纯移动局部。Python IR2 按局部的析构策略核对合并后的出口与覆盖释放，删掉纯移动槽的出口释放、覆盖前释放或移交后的标志清除，分别报 `LEAK_ON_RETURN`、`OVERWRITE_WITHOUT_DROP` 和 `DOUBLE_DROP`。该桥不编码显式存储边界，离域释放只有 Rust 断言。Phase 2 字段投影另有[源码回归](../../scripts/loan_kernel/phase2_replay/tests/whole_calls/fields/lexical.rs)。IR2 桥不编码字段调用，该回归只用同一投影的轨迹核对词法部分。回边图另把纯移动类型改记为词法资源：全词法计划逐路径对照轨迹，混合计划合并两类动作后须与之相同。[回边回归](../../scripts/loan_kernel/rust/tests/flow_flags/mod.rs)覆盖每轮重开离域、槽间赋值，以及经回边移空的纯移动槽与每轮覆盖的词法槽合流。尚未做固定编译器对照。运行 `cargo test --locked --offline --manifest-path scripts/loan_kernel/rust/Cargo.toml --test replay flag_plan::pure_move_slots` 和同一 manifest 的 `--test uniform_returns flow_flags::loop_plans_release_pure_slots`。[混合标志计划](../../scripts/loan_kernel/rust/tests/flag_plan/mod.rs)

#### 混合标志计划的成本

[measure_flow](../../scripts/loan_kernel/rust/examples/measure_flow.rs) 的 `loop-origins`、`loop-joined`、`loop-overwrites`、`dag-overwrites` 可追加 `mixed`，把奇数槽改为纯移动；同样的释放改列为立即释放，断言两类动作的数量。以 #717 之前的 `a7ad59e7e` 为基线（其驱动只测全词法），在 Apple M4、macOS 26.6.2、Rust 1.96.0 release 上每组交替启动三版独立进程七次，取查询耗时与峰值 RSS 的中位数（ms / MiB）。

| 模式 | 块 × 槽 | 基线全词法 | 本版全词法 | 本版混合 |
|---|---:|---:|---:|---:|
| `loop-origins` | 512 × 256 | 6.801 / 12.781 | 6.816 / 12.828 | 7.104 / 12.859 |
| `loop-joined` | 512 × 256 | 14.088 / 12.938 | 14.570 / 12.984 | 14.366 / 13.016 |
| `loop-overwrites` | 512 × 256 | 7.431 / 13.172 | 7.655 / 13.219 | 7.741 / 13.203 |
| `dag-overwrites` | 512 × 256 | 0.259 / 2.312 | 0.249 / 2.344 | 0.286 / 2.375 |
| `loop-overwrites` | 8 × 2 | 0.045 / 1.656 | 0.049 / 1.672 | 0.038 / 1.656 |
| `dag-overwrites` | 512 × 2 | 0.198 / 2.188 | 0.211 / 2.203 | 0.181 / 2.203 |

首轮实现在分流时重建整张覆盖表，全词法 `dag-overwrites` 也要付出这笔开销。同机交替十五次的耗时中位数为：512 × 256 时基线 0.236 ms、改前 0.299 ms、改后 0.231 ms；512 × 2 时依次为 0.197、0.240、0.181 ms。现在没有纯移动局部的图直接跳过分流，混合图只取出纯移动项。该机负载波动明显，另一轮全表各格与上表相差可达四成，三版之间也没有一致的先后；只有改前全词法无环覆盖的增幅在专项交替测量中复现。基线到本版之间还包含 #717 等改动，主表的全词法差值不只来自分流；“改后不再增加可见开销”仅由上述无环覆盖专项测量支持，回边模式没有改前对照。各行峰值 RSS 多出 0.03–0.06 MiB。混合图与同形全词法图处于同一量级。`mixed` 至少需要两个槽；这些入口不跑显式存储开闭，`cargo test` 只编译示例，因此测量驱动不是回归门禁，纯移动释放的正确性由标志计划回归覆盖。以上不构成端到端或长期稳定的提速结论。

### 有限轨迹核验的峰值内存

`verify` 按执行次序将实际事件与候选逐条比较。候选失配后继续检查所选路径，因此路径后段遇到不透明 Inout 时仍报告该操作超出范围。调用者持有候选和路径，每次核验还保存块访问次数与当前持有的实例。`replay` 仍返回完整的事件序列。

[测量样例](../../scripts/loan_kernel/rust/examples/measure_trace_verify.rs)使用三个块、一个根，每轮构造并移交一次。样例按轮次独立构造候选事件。用提交 `e15a4283f31f65132e789b293f51cd0c55bd6938` 的同一份样例分别链接旧内核 `38fe8c6777b50ef1fd0dc6169819e17f5f546e5b` 和该提交的内核。在 macOS 26.6.2 arm64、Rust 1.96.0 release 上，每格取七个独立进程的中位数。计时只覆盖已准备的 `Replay::verify`，峰值 RSS 包含整个进程及候选、路径。

| 轮次 / 事件数 | 旧核验耗时 | 逐事件核验耗时 | 旧峰值 RSS | 逐事件峰值 RSS |
|---:|---:|---:|---:|---:|
| 100,000 | 7.70 ms | 5.01 ms | 16.67 MiB | 8.44 MiB |
| 1,000,000 | 82.53 ms | 49.20 ms | 133.42 MiB | 70.25 MiB |

从独立 Rust package 目录运行 `cargo build --release --locked --offline --example measure_trace_verify`，再运行 `/usr/bin/time -l target/release/examples/measure_trace_verify 1000000`。旧基线需从上述样例提交复制这一个示例文件，再用同一构建命令。此组数值只覆盖成功返回的单根循环。

### 大图上的短轨迹

同一份 `Replay` 可以核验多条路径。每次查询都从第一轮开始计数。最初在 #675 中，完整路径至多八步时，直接数当前块此前出现的次数，整条路径最多比较 28 次，省去按全图块数分配的访问次数表。更长路径沿用按块索引的表，避免反复扫描长循环。八步是保守的成本选择，所有路径仍先核对入口、边和出口。

上面的测量样例也接受三个参数，依次是循环轮次、可达旁路块数和查询次数。入口可以绕过整条旁路，直接进入高编号循环块。每次查询走这条短路。总块数为旁路块数加三，路径步数为轮次加二。输出第二列为所有查询的总纳秒数。单参数仍测原三块图的一次查询。

将同一份扩展样例放入基线 `4d02d166ceb77eae402c0730d1cf5931442fa167` 和本次内核，沿用上述 release 命令构建。在 macOS arm64、Rust 1.96.0 上交替运行，每格取七个独立进程的单次均值中位数，四舍五入。输入、候选构造及整图检查均在计时外。

| 样例参数 | 路径步数 | 基线 | 本次 |
|---|---:|---:|---:|
| `2 0 100000` | 4 | 214 ns | 155 ns |
| `2 16384 20000` | 4 | 2,227 ns | 145 ns |
| `6 16384 20000` | 8 | 2,380 ns | 391 ns |
| `7 16384 20000` | 9 | 2,381 ns | 2,453 ns |
| `1000000 0 1` | 1,000,002 | 48.33 ms | 46.15 ms |

九步样例本次略慢。后两行均保留整图计数表，单机结果无法证明长路径有稳定变化。此组没有测峰值内存。[轮次回归](../../crates/lang-frontend-kernel/tests/finite_trace.rs)核对八步和九步的两个构造点、错误轮次拒绝和失败后的复用。

**按图大小限制比较次数。** 现在仍对至多八步的路径直接计数。更长路径若步数的平方不超过块数的 1/16，也直接计数。这样新增的前缀比较少于块数的 1/32，省去每次查询创建的整图计数表。其他路径继续用表。这个比例是保守选择。4096 块的回归同时经过 16 步和 17 步，核对两侧的实例轮次。

以 `5d328baaf6bba0a2a81bf341bdc4f4e551811ab7` 为基线，沿用上述环境和七进程交替测量方法。每格取七个进程单次查询均值的中位数。16,387 块的九步路径省去 131,096 字节的计数表元素空间。未测进程峰值。

| 样例参数 | 路径步数 | 基线 | 调整后 |
|---|---:|---:|---:|
| `6 16384 40000` | 8 | 332 ns | 324 ns |
| `7 16384 40000` | 9 | 2,507 ns | 426 ns |
| `14 16384 25000` | 16 | 2,912 ns | 975 ns |
| `30 16384 15000` | 32 | 4,624 ns | 2,018 ns |
| `31 16384 15000` | 33 | 4,795 ns | 4,861 ns |
| `7 0 40000` | 9 | 428 ns | 426 ns |
| `1000000 0 1` | 1,000,002 | 41.87 ms | 43.87 ms |

这张大图的分配开销仍会在 33 步出现。百万轮样例仍使用计数表，本次中位数慢约 5%。单机数据不足以证明长路径的稳定变化或实际编译收益。

## 循环体内的显式存储寿命

Rust 中立输入用 `Local.scoped` 区分根槽和显式寿命槽。根槽从函数入口开放，显式槽从关闭状态开始。整图工作列表独立合并存储开闭和值的可用性。每个操作数都要求存储已开放，显式槽在正常返回前必须关闭。这样即使一条分支上的槽开放但仍为空，而另一条上从未开放，也能在合流后的访问处发现错图。仅某一臂初始化时，两个分支都可以关闭已开放的存储，只有实际持值的分支产生析构义务。

有限路径重放按输入中的 `StorageDead` 顺序记录持有槽、动态实例及具体语句位置。它按中立输入给出的词法边界次序重放。单个 Boolean 提前返回分支的嵌套词法边界已由下文的 Phase 2 宿主从源码导出。旧 DAG 返回清理接口遇到可达的显式边界会报告 `Unsupported`，避免遗漏中途析构。此处只验证具名整值资源和正常控制流。

复用[循环内转移原生样例](../../scripts/loan_kernel/differential_cases/loop-resource-transfer.ko)和[Python 轨迹用例](../../scripts/tests/test_ir1_loop_resources.py)。在 0、1、2 轮中，Rust 在每次转移目标关闭时各记录一次本轮资源的析构，转移源关闭时没有重复事件。两份固定编译器运行同一源码均退出 0，两者的 15 行输出与 Python 预期及 Rust 示例逐字节一致。在独立 Rust package 目录执行以下命令即可重放。

```sh
cargo run --quiet --locked --offline --example trace_scoped_loop |
  diff -u ../differential_cases/loop-resource-transfer.stdout -
```

[定向回归](../../crates/lang-frontend-kernel/tests/scoped_storage.rs)同时验证了混入上一轮身份会被拒绝、交给 Own 形参后关闭空槽不重复析构，以及条件初始化路径的清理差异。后两项属于中立输入测试。原生观测只覆盖上述固定样例。

独立具体状态解释器比较 150,000 张小图，覆盖 467,272 个具体状态，其中 87,160 张图没有可达 Return。整图判定、69,922 条选定正常路径的结果及旧 DAG 入口的适用边界均与 Rust 一致。

### 显式存储寿命的全部无环返回路径

`cleanup::trace::all_returns(&input)` 将每条完整块路径映射到按执行顺序排列的事件。路径中途的整值交付和存储关闭都保留语句位置、当前 owner 和初始化点；返回时记录根槽的清理义务。没有事件的路径也有独立条目。结构校验覆盖不可达块。入口仅沿可达边检查环，对可达图完成所有权检查，再按全图路径预算和调用效果预检。可达的不透明 Inout 会使整个查询报告范围外。旧 `graph::validate → analyze → plan` 继续限定于只需要返回动作的输入。

入口与返回都计入 4096 个路径前缀的预算。十个串联菱形中，每个左臂构造并在离域时清理一个资源，同时一个根资源活到出口。实测得到 1024 条路径、21504 个路径键块编号和 6144 条事件。第十一个菱形在枚举前报告超限。前缀预算限制控制流展开规模，每块的语句数和实际输出事件量另计。运行 `cargo test --offline --locked --manifest-path scripts/loan_kernel/rust/Cargo.toml --test all_return_traces` 可重放这些边界。 [定向回归](../../crates/lang-frontend-kernel/tests/all_return_traces.rs)

对固定的嵌套词法作用域样例，手写图自动枚举出提前返回与正常返回两条路径。依照源码调用次序，将事件对齐到打印位置，两份固定编译器的 15 行原生输出均逐字节吻合。调换提前返回臂的两个关闭点后，输出顺序对照失败。此例以宿主已提供的存储边界为输入。从真实源码推导同一组边界的验证见下节。 [中立图与打印位置](https://github.com/Halckon/Koven/blob/10e292bbe3f934c9af6302657b5d5572810f4a2f/scripts/loan_kernel/rust/tests/nested_exits.rs) · [原生源码](https://github.com/Halckon/Koven/blob/10e292bbe3f934c9af6302657b5d5572810f4a2f/scripts/loan_kernel/differential_cases/nested-lexical-exits.ko)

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

## 无环图上的离域、覆盖与出口析构

`cleanup::dag_flags(&input)` 先验证可达拓扑序、显式存储寿命和所有权，再沿拓扑序合并每个槽可能持有的构造点。它按块和语句位置分别记录离域与覆盖动作，按返回块记录逆声明序出口动作。多个槽在同一个 `return` 区间关闭时，各自保留独立位置。已移空的槽关闭时没有析构动作。[计划入口](../../crates/lang-frontend-kernel/src/cleanup/flags.rs) · [来源合流](../../crates/lang-frontend-kernel/src/cleanup/origins.rs)

条件性只取决于到达该清理点的路径。所有到达路径都持值时，即使来源不同，也直接析构当前实例。部分路径持值时查询占用标志。标志初始为假，先读取旧值决定本次动作，再执行该语句的标志写入。离域清零，重开后可建立新的来源。逐槽集合仅描述可能来源，完整路径上的实例组合和输出顺序由轨迹重放核对。[占用与重开回归](../../scripts/loan_kernel/rust/tests/return_flags/mod.rs)

在 11 个串联分支的对照中，完整枚举超过 4096 个路径前缀的预算，摘要仍给出前 10 个分支内的离域动作及最终出口。所有权检查自身的具体入口预算仍适用。旧 `graph::validate` 和 `return_flags` 继续用于根槽计划。[预算及拒绝顺序](../../crates/lang-frontend-kernel/tests/all_return_traces.rs)

独立具体状态解释器在三槽、双出口模板上交换两臂的入口占用、合流后操作和晚出口操作。根槽与显式寿命两组共 123,008 张图，19,996 张接受，103,012 张拒绝。79,984 条合法路径上的标志、清理位置、来源和出口顺序均吻合。

下文六份嵌套源码逐点核对摘要与轨迹的槽、来源和退出位置。#600、#631 各运行六份原件与轨迹生成的打印见证，前五份各 73 字节，提前臂增加资源后为 77 字节。原生输出用于核对路径顺序。该项单独计数，#519 的条件析构原生缺口仍见原记录。[源码回归](../../scripts/loan_kernel/phase2_replay/tests/source_cleanup/scoped_exits.rs)

## 回边上的静态清理点

`cleanup::flow_flags(&input)` 先检查整图结构和可达所有权，再沿回边合并各槽的构造位置和占用条件。首次进入函数时槽为空，即使入口本身有回边，也要保留首次为空的可能。来源增加或持有条件由必然变成可能，都要向后传播。入口状态收敛后，每个可达块只生成一次清理动作和标志写入。没有返回块的环也能产生覆盖或离域动作。[工作队列](../../crates/lang-frontend-kernel/src/graph.rs) · [来源合流](../../crates/lang-frontend-kernel/src/cleanup/origins.rs)

来源集合按静态构造位置去重。自环反复执行同一个覆盖语句时，第一次可跳过旧值析构，后续每轮析构前一实例。具体轮次由 `trace::replay` 核对。各槽独立汇总，跨槽组合仍须按路径判断。有回边的查询保留每个可达块的入口槽表，开销随活槽和来源集合增长。已知无环时可继续用 `dag_flags` 的单次拓扑遍历。[回归](../../scripts/loan_kernel/rust/tests/flow_flags/mod.rs)

运行 `cargo test --locked --offline --manifest-path scripts/loan_kernel/rust/Cargo.toml --test uniform_returns flow_flags::`，可在指定的有限返回路径上单独执行计划中的守卫和写入。每条路径从全假开始，每条语句先选择清理动作，再按序写标志。测试将覆盖、离域和返回动作与轨迹逐项对照，核对步骤、语句、槽、动作种类、顺序及实际来源是否在集合中。自环和重开局部的实例轮次另有手写预期。提前置位、漏清位、动作错位或乱序、来源不符均有反例。这项检查只覆盖所选路径，无法排除多余的静态来源。无返回环单独核对静态计划。

独立解释器在三槽模板上枚举 123,008 张有环图。17,510 张接受、105,498 张拒绝，分类一致。接受图按块和各槽静态来源去重，共核对 297,790 个入口状态，清理位置、来源、条件和顺序一致。拒绝顺序另有定向回归。分别忽略占用条件变化和来源增长时，对应回归均失败。本项只验证离线中立图，#519 原生缺口继续单列。

### 从 Phase 2 投影计数循环

[计数循环入口](../../scripts/loan_kernel/phase2_replay/tests/cleanup_input/counted.rs)选择单个 `Int` 形参的顶层函数。末尾是相邻的 `var i = 0` 和 `while (i < limit)`，每轮第一句是 `i = i + 1`。宿主核对符号、类型、赋值和两个字面量，无分支时把入口、条件、循环体、返回投影为四块。循环前和每轮递增后的资源操作复用根槽投影，循环体另可声明不可变资源局部，并可有下述一次分支。除下述单臂末尾的裸返回外，跳转、嵌套循环和更深的分支仍超出范围。内核在整图上求解。测试另外指定 0、1、2 轮的有限路径，逐个核对动态实例。原有 Boolean 入口仍独立选择。

用[四份源码](../../scripts/loan_kernel/phase2_replay/tests/source_cleanup/counted.rs)对照 #600 和 #631。表中两版结果一致，退出码依次为 `check` 和 `run`。

| 循环操作 | 离线结果 | 原件退出码与证据 |
|---|---|---|
| 每轮覆盖 | 覆盖和返回都必持有，可能来自初值或循环构造 | 0 / 0，6 行输出逐字节吻合 |
| 进入循环前消费初值，每轮覆盖 | 首轮跳过旧值，零轮返回无清理 | 0 / 2，生成目标文件时 lowering 返回 `InvalidModel` |
| 每轮覆盖后消费 | 仅首轮覆盖或零轮返回需清理初值 | 2 / 2，所有权分析保留 deferred codegen facts |
| 每轮消费且无回填 | 可能第二次移交，整图拒绝 | 1 / 1，L0131 主区间和来源均为 `309..317`，离线首错指向同一实参 |

将前三份分别按调用轮数展开成直线函数，保留资源操作并移除计数器。两版均通过检查和运行，输出分别为 6、9、9 行，逐字节符合预期。两份循环原件的原生缺口与 #519 分别跟踪。#518 的十例基线继续单独复放。

### 每轮开启和关闭词法槽

循环体内的 `val` 可直接构造资源，或从仍持值的同型槽移交。每轮在声明处开启存储寿命，在回边前按声明逆序关闭全部局部槽。已移空的槽也要关闭。移交给外层根的实例可以跨轮存活，来源仍指向本轮构造处。[循环回归](../../scripts/loan_kernel/phase2_replay/tests/source_cleanup/counted.rs)

以同一计数循环替换每轮覆盖语句，#600、#631 各对五份原件执行 `check` 和 `run`。每轮在局部间移交、继续移交给根两例各输出 42 字节，析构顺序分别为先局部和先旧根。三个局部逆序析构输出 84 字节，移交后再声明一个局部输出 57 字节。四例均逐字节符合预期。第五例在 `val moved = fresh` 后再次消费 `fresh`，两版 L0131 的读取区间 `372..377` 和先前移交区间 `350..355` 与离线结果一致。直接覆盖和先开启词法槽再构造的静态语句编号分别为 0、1。

### 计数循环内的条件移交

递增后允许一次同一对符号的 `if (i < limit)`。两臂可各自声明不可变资源局部。公共后缀也允许同类声明和已有直线资源操作。省略的假臂为空。继续执行的臂进入公共后缀，再逆序关闭本轮局部并回到循环头。[分支回归](../../scripts/loan_kernel/phase2_replay/tests/source_cleanup/counted/branches.rs)对 0 至 3 轮指定实际路径。单臂把 `fresh` 移交给根时，只有保留它的分支需要离域析构。两臂分别移交和消费时无需该标志。若分支已用 `consume` 消费同一局部，后缀重复消费可定位到先前实参。

公共后缀只在继续执行的路径开启局部槽。每轮先逆序关闭后缀槽，再关闭分支前的槽。提前返回时不会开启后缀槽。若任一到达后缀绑定的路径上源槽仍为空，绑定会被拒绝。已返回的臂不参与合流。

在 #663 上加入后缀声明，用 #600 和 #631 各对照 30 份源码。

- 9 份原件的输出与按实际轮次回放的消费、析构次序逐字节相同。11 份移动拒例的首个主区间匹配，7 份先前位置也匹配。另 4 份因多来源或恢复后还有失败而返回空。
- 5 份离线所有权通过，原件因缺少 codegen facts 退出 2。其中 4 份只有分支前的槽需要占用标志。其中一例删去整个后缀后仍能复现原生缺口。
- 其余 5 份覆盖可变后缀声明、第二个条件、后缀返回和同域重复声明。前四份超出投影范围，最后一份在名称阶段被拒绝。

分支内声明按符号身份分配不同的槽。每臂在自己的末尾逆序关闭本臂局部，移空的槽只结束存储寿命。另一臂未开启这些槽。合流后读取同名外层变量仍指向外层槽。回归逐项核对关闭位置、构造点、实例轮次和先前移动区间。

以分支回归中的同名局部样例增加 `observe(3)`，#600、#631 的 `check` 和 `run` 一致。两臂分别构造两个局部、真臂移交给根、后缀消费外层的原件和逐轮展开均输出 186 字节。真臂仅执行 `val fresh = fresh` 时，原件因 deferred codegen facts 退出 2，保留臂内作用域的展开输出 66 字节。再在后缀消费外层时，原件 L0131 的主区间 `395..400` 和先前移交区间 `371..376` 与离线结果一致。另将一臂私有的 `inner` 用于对侧或后缀，三个方向均在名称解析时报 L0080。

整图保留两条边，不推导整数可达性。例如只有假臂消费 `original` 时，实际只在末轮消费一次。图仍允许再走假臂，离线拒绝的当前和先前读取指向同一位置。两版原生原件也在同一位置报 L0131，按实际轮次展开后通过。

原生对照从上述测试的 `SOURCE` 增加 `observe(3)`，以 `val fresh = Resource("next")`、分支和可选后缀替换每轮覆盖。#600、#631 分别对 21 组原件及逐轮独立 `block` 展开执行 `check`、`run`，两版结果一致。原件 5 组通过且输出匹配，包括两臂分别移交和消费的两个方向（各 90 字节）。10 组因 deferred codegen facts 退出 2，包括省略假臂的单臂移交。6 组报 L0131。展开后 16 组通过、5 组仍报 L0131，只有上述末轮消费从拒绝变为通过。组数按样例计，空假臂与省略假臂的展开相同。展开结果不能填补原件的原生缺口，#519 仍单列。

下表可重建各组。三列元组依次为真臂、假臂、公共后缀。用 `M` 表示 `original = fresh`，`F` 表示 `consume(fresh)`，`R` 表示 `consume(original)`，`N` 表示 `original = Resource("reset")`，`P` 表示 `println("keep")`。`-` 省略，`0` 保留空臂。按 `if (round < limit) { 真臂 } else { 假臂 }` 单行替换，空臂保留两空格。后缀逐句另起一行，与分支同缩进。展开时每个轮数单独生成函数，每轮一个独立块，只保留实际执行的臂。

| 原件结果 | 真臂、假臂、后缀 |
|---|---|
| 通过 | `M,F,-` · `F,M,-` · `N,-,F` · `P,-,F` · `F,F,-` |
| 缺原生证据 | `M,-,-` · `M,0,-` · `M,P,-` · `0,M,-` · `F,-,-` · `M,-,RN` · `M,N,R` · `M,F,RN` · `F,M,RN` · `M,-,N` |
| L0131 | `M,-,F` · `F,-,F` · `0,F,F` · `M,-,R` · `0,R,-` · `M,F,R` |

在本切片父版 #656 加上分支投影后，离线接受 15 组。按具体路径还原消费和析构的顺序，与展开输出去掉独立的 `keep` 打印后一致。6 组拒绝的主区间与原件一致。含跨槽赋值的三组（`M,-,F`、`M,-,R`、`M,F,R`）查询先前移动仍返回 `Unsupported`，其余三组定位一致。在与 #632（`391871c8`）的本地合并预演中，同一组输入的 6 个先前位置全部吻合。此结果只适用于组合版本。

### 计数循环单臂提前返回

允许一臂以裸 `return` 结束。投影在关键字处先逆序关闭该臂的槽，再逆序关闭本轮的槽，最后由返回边清理根。移空的槽只关闭存储。另一臂保留本轮槽，继续执行公共后缀和回边。[回归](../../scripts/loan_kernel/phase2_replay/tests/source_cleanup/counted/branches.rs)核对第三轮提前返回时的析构顺序、根中保留的第二轮实例，以及继续臂重复消费的主区间和先前位置。

回归中的 `return_source` 生成下列前五份源码，入口依次传入 0、1、2、3。#600 和 #631 对同一组九份原件分别执行 `check` 和 `run`，结果一致。

- 真臂消费、假臂新建局部后返回，后缀用新构造覆盖根。按有限轨迹的构造点和消费事件还原的输出与原件逐字节一致，共 120 字节。
- 省略假臂，后缀消费本轮局部。真臂直接返回、消费后返回、移交给臂内槽后返回，分别匹配 59、75、59 字节。去掉消费后的返回，两版报 L0131，主区间 `412..417`、先前消费 `379..384` 与内核一致。
- 两臂均返回（有或无后缀）以及裸返回后臂内仍有语句，共三份原件能运行，宿主拒绝投影。另一个带值返回 `return consume(fresh)` 在类型检查时即报 L0087。

这些输出只核对指定路径。整图仍检查另一臂和回边。#519 原件的原生缺口保持单列。

### 计数循环的移动诊断顺序

[源码宿主](../../scripts/loan_kernel/phase2_replay/tests/cleanup_input/counted.rs)先检查整图。只有整图报告移动失败时，才在私有投影上把本轮末尾改为返回，保留本轮两个分支、共同后缀和所有关闭操作。若本轮首错在循环体内，按该图选择主区间、槽和先前消费位置。入口已有错误时沿用整图。首轮合法时按下文检查回边来源。来源查询独立保留 `Unsupported` 和无唯一来源的区别。清理摘要和轨迹始终使用含回边的图。[诊断回归](../../scripts/loan_kernel/phase2_replay/tests/source_cleanup/counted/diagnostics.rs)

例如每轮先 `val saved = original` 再 `consume(original)`。整图还检查下一轮的绑定，按源码顺序会选中更早的绑定位置。宿主对照 v1 时报告本轮消费，并把绑定作为先前移动。删除消费后，只剩回边错误，主区间和先前位置都指向绑定。

在 #663 上增加该查询，#600 与 #631 各对 22 份计数源码执行 `check` 和 `run`。两版结果一致。19 份报 L0131，1 份原件通过并输出 69 字节，2 份原件因待补 codegen facts 退出 2。宿主接受后三份的所有权图。19 份拒例中，直接取整图首错时有 8 份主区间匹配，按本轮选择后有 18 份匹配。改选的 10 份中，6 份得到唯一来源，3 份没有唯一结果，1 份槽间赋值的主区间匹配但父版来源查询返回 `Unsupported`。此前发现的六份回边派生首错都在这 10 份内，其中五份得到唯一来源，一份有两个失败操作。

### 仅回边失败时的共同来源

两臂都消费同一根，真臂随后返回，只有假臂能把空槽带到下一轮。直接取整图最早的失败读取会选中真臂。计数宿主在首轮合法、整图报告移动失败时，改用[共同来源查询](../../crates/lang-frontend-kernel/src/ownership/prior_move.rs)。只有所有可达失败都是同一根的移动拒绝，而且各条合法执行前缀首次失败都指向同一消费站点，才用该站点同时定位主区间和先前移动。消费也可能发生在两臂之后。共同来源为空时，主区间按下文的多来源规则选择。

原有 `unique_prior_move` 仍要求单个失败操作。本轮内已有错误时也继续要求单个失败操作。两臂分别消费后又在公共后缀读取时，v1 可标出其中一个位置，离线查询仍要求唯一来源。[内核反例](../../scripts/loan_kernel/rust/tests/prior_move/mod.rs)覆盖多根、不同站点共用区间、借用拒绝及结构错误优先级。

在 #664 上加入共同来源后，上述 19 份拒例的首区间全部匹配。12 份返回唯一来源且位置匹配，6 份返回 `None`，1 份槽间赋值的来源查询仍为 `Unsupported`。另用 #600、#631 各检查和运行 53 份源码。按两臂的操作独立枚举循环头状态，比较首次失败与恢复后仍可发现的其他错误。53 份宿主结果与独立预期一致。

- 不含槽间赋值的 41 份中，24 份有共同来源，主区间和先前位置均与 v1 一致。13 份有多个失败槽或多个来源。另 4 份所有权图通过，原件仍缺 codegen facts。
- 含槽间赋值的 12 份中，11 份保留移动拒绝并单列来源查询限制，1 份所有权图通过。上述分类限于本切片父版支持的操作。合入主干后 `ReplaceFrom` 已进入来源查询，这些含槽间赋值源码的来源结果尚未重新核对。

### 多个回边来源的首条诊断

首轮合法、整图报告移动失败且共同来源查询返回空时，[计数宿主](../../scripts/loan_kernel/phase2_replay/tests/cleanup_input/counted/backedge.rs)沿投影中的单轮路径选择主槽和主区间。

- 任一臂先读后写，下一轮就可能读到该根的旧值。提前返回的臂也参与这项判断。
- 只有抵达回边的路径才能留下消费位置。每条路径按根保留最后一次尚未被写入覆盖的消费。忽略本轮局部槽。
- 从可能被下一轮读取的根中，选源码区间最早的一处。即使只剩一个展示候选，先前位置仍由独立的共同来源查询决定。查询受限、没有候选或图形超出该投影时保留整图错误。

例如真臂依次消费 `original`、`other` 后返回，假臂按相反顺序消费并继续。下一轮可能先读空的 `original`，但两次未恢复消费都来自假臂，首条应定位到假臂的 `other`。宿主只报告首条。[诊断回归](../../scripts/loan_kernel/phase2_replay/tests/source_cleanup/counted/diagnostics.rs)

以 #665 为父版，用 #600、#631 的 `check` 结果对照 58 份变体，覆盖交换声明和分支顺序、恢复后再次消费、返回及公共后缀。56 份回边拒例中，主槽与主区间同时匹配的数量从 41 增至 56，其中 6 份同时修正槽号。14 份有共同来源，42 份保持空。另 2 份离线通过，原件缺 codegen facts。上述 19 份拒例的首区间保持匹配。另 53 份中，48 份拒例的首区间匹配从 35 增至 43，仍有差异的 5 份均涉及父版尚不支持的槽间赋值来源查询。

### 回边入口的来源集合成本

每槽只有一个构造点时，直接保存该位置。合流产生多个位置后共享集合，新增位置才需要写入。若迟到的前驱已经包含当前全部来源，后继可直接沿用前驱集合。各槽的占用条件独立更新。每个可达块仍保存入口槽表，公开结果仍按构造位置有序输出。[来源表示](../../crates/lang-frontend-kernel/src/cleanup/origins.rs) · [重叠来源和独立出口](../../scripts/loan_kernel/rust/tests/return_resources/mod.rs)

以 `c62c3814d08e5a7614874283837e3e52b6ed5653` 为基线，两侧用相同的 [measure_flow](../../scripts/loan_kernel/rust/examples/measure_flow.rs) 驱动和 release 库。macOS arm64、Rust 1.96.0，每组交替启动七对独立进程，取查询耗时和进程峰值 RSS 的中位数。复测时将本版驱动放入基线检出，沿用上文的采样命令，将入口、块数和槽数换成表中参数。

| 模式 | 块 × 活槽 | 基线 ms / MiB | 本次 ms / MiB |
|---|---:|---:|---:|
| `loop-origins` 单来源跨空块 | 512 × 256 | 43.612 / 37.000 | 11.049 / 12.781 |
| `loop-joined` 各槽第二来源迟到 | 512 × 256 | 81.191 / 37.109 | 28.318 / 12.938 |
| `loop-overwrites` 逐块覆盖槽 0 | 512 × 256 | 48.806 / 37.297 | 11.702 / 13.141 |
| `loop-overwrites` 单槽 | 512 × 1 | 0.472 / 2.344 | 0.415 / 2.313 |
| `loop-overwrites` 小图 | 8 × 2 | 0.065 / 1.688 | 0.051 / 1.656 |
| `dag-overwrites` 拓扑遍历 | 512 × 256 | 0.291 / 2.328 | 0.309 / 2.297 |
| `dag-overwrites` 单槽 | 512 × 1 | 0.241 / 2.188 | 0.245 / 2.188 |

这组测量中，宽槽回边的入口快照占用下降。无环覆盖对照耗时略增。另一次采样中，8 块、2 槽的循环覆盖耗时从 0.060 ms 增至 0.073 ms，小图变化方向并不稳定。初版给每个单来源也分配共享集合，单独复测发现无环连续覆盖有额外开销，因此只在多个来源合流后分配。

## 嵌套作用域的正常离域与提前返回

[原生样例](../../scripts/loan_kernel/differential_cases/nested-lexical-exits.ko)在函数根声明 root，外层声明 a、b，内层声明 c、d。正常路径离开内层后才声明 tail。提前返回路径直接从内层退出函数。两份固定编译器分别执行同一源码，都以 0 退出且标准错误为空，[15 行标准输出](../../scripts/loan_kernel/differential_cases/nested-lexical-exits.stdout)逐字节一致。

| 路径 | 观测到的输出顺序 |
|---|---|
| 正常离域 | fallthrough → d → c → after-inner → tail → b → a → after-outer → root |
| 提前返回 | early → d → c → b → a → root |

[Rust 测试](../../scripts/loan_kernel/rust/tests/nested_exits.rs)按手写中立图上的事件定位构造点、持有槽和析构位置，两条路径均与原生观测逐行相符。交换提前返回时两个内层槽的关闭顺序，存储仍合法，原生对照能检出错误。[Python 对照](../../scripts/tests/test_ir1_loop_resources.py)从[独立的声明与嵌套输入](../../scripts/loan_kernel/differential_cases/nested-lexical-exits.dp)推导两条路径的析构次序。该证据覆盖固定样例的两条路径；从一般 Koven 源码导出 Rust 存储边界仍待验证。

## 从源码推导嵌套作用域的析构顺序

[Phase 2 宿主](../../scripts/loan_kernel/phase2_replay/tests/cleanup_input/scoped.rs)从已解析的 Boolean 形参、名义资源构造和局部声明生成无环图。每个嵌套声明进入当前词法作用域。正常离域时按声明逆序关闭本层槽，提前返回时由内向外关闭当时已开放的槽。根资源由返回处清理。切片接受单个无 else 的提前返回分支。

词法域中的直接调用复用[根槽调用投影](../../scripts/loan_kernel/phase2_replay/tests/cleanup_input/roots.rs)。除内建打印外，允许将一个具名资源整值交给已解析的同步 `Unit` 函数。形参必须是 `own`，函数体只能为空或依次打印字符串字面量。调用先产生函数体输出，再释放实参实例。提前返回和正常离域都只清理仍持有的实例。[遮蔽、重复交付及范围反例](../../scripts/loan_kernel/phase2_replay/tests/source_cleanup/scoped_output.rs)

在主干 `50818712` 上加入该投影，用 #600、#631 各对照 41 份单文件源码。9 份正例的入口输出与打印见证逐字节一致。19 份移动拒例的首个主区间全部匹配。另查内核的先前移动，8 份返回匹配区间，8 份多错和 3 份涉及声明恢复的单错返回空。其余 13 份超出投影范围，原件均通过 `check`，其中 2 份 `run` 报 `UnsupportedNode`。

[回归](../../scripts/loan_kernel/phase2_replay/tests/source_cleanup/scoped_exits.rs)通过 `trace::all_returns` 枚举正常与提前返回两条路径，以构造语句的源码区间识别资源实例，再核对每个关闭点和动作次序。原例正常路径依次析构 `d, c, tail, b, a, root`，提前路径依次析构 `d, c, b, a, root`。在提前臂声明 `arm` 时，只有提前路径多出第一次析构 `arm`。此项回归核对资源事件。普通打印与析构的完整交错由下节另行重放。

以[固定源码](../../scripts/loan_kernel/differential_cases/nested-lexical-exits.ko)分别交换外层 `a/b` 和内层 `c/d` 的声明顺序，包含原例共四份。另两份分别让内层声明遮蔽外层同名槽、在提前臂增加资源。三份固定编译器分别执行这六份源码的 `check` 与 `run`。18 次原生运行的 stdout 均逐字节符合预期，前五份各 15 行，分支局部资源一份 16 行，stderr 均为空。将宿主的关闭顺序改为声明正序时，原例及声明交换回归都失败。[原例预期](../../scripts/loan_kernel/differential_cases/nested-lexical-exits.stdout)

在含 [#546 轮换脚本](https://github.com/Halckon/Koven/blob/6c54720616bfd6d5936f198bc7d61dd856d9f0b8/scripts/loan_kernel/replay_phase2_baseline.sh)的检出中，以下两行固定同一份宿主，分别选择较早前端与本次主干前端。两次独立构建各通过 9 项字段测试和 14 项源码清理测试。

```sh
scripts/loan_kernel/replay_phase2_baseline.sh 98b7aa66340c42e3eb6c1b91615682a7366c589a bff0be0eef54f5d18b2581f1d2ee5301ee609570
scripts/loan_kernel/replay_phase2_baseline.sh 98b7aa66340c42e3eb6c1b91615682a7366c589a 6c54720616bfd6d5936f198bc7d61dd856d9f0b8
```

### 对照普通打印与析构的执行次序

[离线宿主](../../scripts/loan_kernel/phase2_replay/tests/cleanup_input/output.rs)把每次普通打印的实参区间记在所在块的下一条所有权操作之前。同一位置的打印保留源码次序。宿主沿内核实际选出的清理路径，将每次析构关联到被释放实例的构造实参，再依执行顺序给出所有输出字面量的区间。把原例的 `fallthrough` 移出内层块后，正常路径从 `fallthrough, d, c` 变为 `d, c, fallthrough`。提前路径的输出相同。[顺序回归](../../scripts/loan_kernel/phase2_replay/tests/source_cleanup/scoped_output.rs)

[重放示例](../../scripts/loan_kernel/phase2_replay/examples/scoped_print_witness.rs)用已验证的原始字面量生成只含 `println` 的 Koven 对照程序，转义交由同一个固定编译器处理。`--from-main` 从同一份单文件 Phase 2 快照读取零参 `Unit` 入口，按语句顺序展开位置实参为 Boolean 字面量的目标调用，并保留入口自身的常量打印。指定 `false true` 等实参仍可单独重放所选函数的调用序列。在仓库根目录设置 `KOVENC` 为固定工件的绝对路径，以下命令比较同一工件上两份程序的退出结果和输出。

```sh
(
  set -e
  source_file=scripts/loan_kernel/differential_cases/nested-lexical-exits.ko
  replay_dir=$(mktemp -d)
  cargo run --quiet --locked --offline --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml \
    --example scoped_print_witness -- "$source_file" observe --from-main > "$replay_dir/witness.ko"
  "$KOVENC" run "$source_file" > "$replay_dir/original.stdout"
  "$KOVENC" run "$replay_dir/witness.ko" > "$replay_dir/witness.stdout"
  cmp "$replay_dir/original.stdout" "$replay_dir/witness.stdout"
)
```

六组源码分别覆盖原例、移动打印、连续同值打印、Unicode 与转义、提前臂局部资源、倒序调用。三份固定 macOS arm64 工件各执行六对原例和生成程序。18 对均退出 0、stderr 为空，stdout 逐字节相同且与各变体预期吻合。此切片沿用上一节的类型和控制流范围。

固定宿主与示例提交为 `997c816d23555a5e642518fe130da4b061f676de`。用上节轮换脚本分别选择前端 `bff0be0eef54f5d18b2581f1d2ee5301ee609570` 和 `b8fd9bcd5157ac9d7091819ff96159434fa155bb`，两次独立构建各通过 9 项字段测试和 17 项源码清理测试。

[入口回归](../../scripts/loan_kernel/phase2_replay/tests/source_cleanup/scoped_main.rs)覆盖正常、倒序和重复调用，入口穿插打印，私有顶层入口与同名成员，空入口及纯打印入口。参数为 Boolean 的普通重载、返回 Int 或用户泛型类型的重载均可与零参入口共存；宿主使用前端的内建 Result 声明身份区分标准类型。零参 Unit 与接收 `Array<String>` 的 Unit 入口同时存在时报告歧义。正式 Result 入口和项目入口另有运行合同。

在三份固定工件上各重放九组入口正例，27 对原程序和生成程序的退出码、stderr 与 stdout 全部吻合。另有五份边界源码。调用其他函数、使用计算得到的 guard、入口含局部声明三例可原生运行，宿主均报告超出当前范围。只有成员 main、存在两个可用 Unit 入口两例，三个工件的原程序均退出 2，宿主也拒绝生成。投影只读取通过基础类型检查的快照；验收整程序可执行性时仍须实际运行原程序。

早期入口基线只读用户文件。当时 `Result.Err` 在名称解析阶段停止，用户声明同名 `Result` 时只有固定编译器报告标准库冲突。新宿主的验收见[入口重放的标准声明](#入口重放的标准声明)。

固定入口重放宿主为 `b09e275e41417644012e3c5801d49c64ac4e31ba`，在上述两份前端提交上各通过 9 项字段测试和 23 项源码清理测试。

### 声明转移后的析构位置

对 `val dest = src` 和 `var dest: Resource = src`，宿主根据已解析的局部符号、精确资源类型和右值区间发出整值 `Transfer`。构造身份沿转移保留。当持有资源的目标槽退出时，回放输出原构造的字面量。此前已经移空的源槽随后关闭，不再产生析构输出。[正反例](../../scripts/loan_kernel/phase2_replay/tests/source_cleanup/scoped_output.rs)核对同值字面量的不同源码区间、同名槽、正常离域和提前返回，也核对双移诊断的主区间。赋值覆盖、借用声明和字段表达式均超出此声明切片。

三份固定编译器各对照五组原程序与 `--from-main` 生成程序，涵盖根槽转入内层、连续转移、只在提前返回臂移走、从根槽中转以及同名声明。15 对均退出 0、stderr 为空，stdout 与人工列出的顺序逐字节吻合。另将同一源槽移走两次，三个编译器都报告 L0131，内核返回 `MOVE_UNAVAILABLE`，主区间同指第二次读取的四个字节。这些程序的提前路径直接返回。另以三份工件重放 #519 原始合流语料的 `check` 和 `run`，六次均退出 2、stdout 为空，错误仍为 `ownership analysis contains deferred codegen facts`。

固定声明转移宿主为 `835f7947c8c35128fdae9ddbf55dc54896bc7631`。用基线轮换脚本分别配合前端 `bff0be0eef54f5d18b2581f1d2ee5301ee609570` 和 `b8fd9bcd5157ac9d7091819ff96159434fa155bb`，各通过 9 项字段和 27 项源码清理测试，零跳过。

## 真实形状与规模档位

此前各项测量都用人为构造的链、菱形和宽槽图。本节先统计仓库现有 Koven 源码中每个可调用体的形状，再按统计结果确定测量档位。所有权分析在函数内进行，被调方只以摘要参与，所以项目规模只线性放大可调用体个数；最坏成本取决于单个可调用体的形状。

### 语料形状

[corpus_shape](../../scripts/loan_kernel/phase2_replay/examples/corpus_shape.rs) 用 v1 词法与语法分析器读取 `.ko` 文件。具名函数、`deinit` 和 lambda 各算一个可调用体，AST 节点归入区间最内层的可调用体。块数是 AST 上的近似，不是 v1 SSA 的实际块数，也未计 `?` 传播、`!!`、`as?` 等出口：入口记 1；`if` 有 else 加 3、无 else 加 2；`when` 每臂加 1，另加汇合 1；循环加 3；`&&`、`||`、`?:` 和安全成员访问各加 2；`return`、`break`、`continue` 各加 1。槽数取形参、具名局部和调用结果之和，不含无名临时值，未与 v1 lowering 的实际槽表对照。带 Error 诊断的文件是失败用例或恢复语料，只计数，不计入形状。手算核对 `while-flow-0330/success.ko` 的 `normal`：9 槽、5 块，与工具输出一致。

在主干 `56306b5cb` 上从独立宿主目录运行 `cargo run --release --locked --offline --example corpus_shape -- crates=<仓库>/crates conformance=<仓库>/conformance scripts=<仓库>/scripts docs+editors=<仓库>/docs,<仓库>/editors`。两次运行的输出逐字节相同。

| 语料 | 文件（含 Error 诊断） | 可调用体 | 块 P50/P90/P99/最大 | 槽 P50/P90/P99/最大 | 循环 P99/最大 | 块 × 槽最大 |
|---|---:|---:|---|---|---|---:|
| `crates` | 488（26） | 2,129 | 1/8/18/196 | 3/12/32/198 | 2/4 | 38,808 |
| `conformance` | 174（2） | 324 | 3/8/19/25 | 3/9/27/43 | 2/2 | 675 |
| `scripts` | 56（0） | 170 | 1/4/5/5 | 2/8/10/17 | 1/1 | 68 |
| `docs`、`editors` | 21（14） | 16 | 1/5/15/15 | 1/4/13/13 | 3/3 | 195 |

最大的可调用体是 `crates/lang-cli/tests/fixtures/checked-integer-conversion-0327/success.ko` 的 `main`，含 65 个带 else 的 `if`，196 块、198 槽、无循环。其余可调用体均不超过 51 块、154 槽。现有语料全部是标准库、测试夹具、一致性探针和教程，没有大型真实项目；大档和超大档只能按上界外推，不能代表真实分布。

### 档位基线

档位按上表取整：S 为 8 块 × 12 槽，覆盖块与槽的 P90；M 为 32 × 32，覆盖 P99；L 为 256 × 256，覆盖已观察到的最大值；XL 为 4,096 × 4,096，只作压力上界，约为最大实例的 430 倍。图形状沿用 [measure_flow](../../scripts/loan_kernel/rust/examples/measure_flow.rs) 的链与回边，与真实分支结构不同。Apple M4、macOS 26.6.2、Rust 1.96.0 release，同一档内四种查询交替启动，各取七个独立进程的查询耗时和整进程峰值 RSS 中位数。

| 档位 | 块 × 槽 | `dag-analyze` µs / MiB | `loop-flow` | `dag-overwrites` | `loop-origins` |
|---|---:|---:|---:|---:|---:|
| S | 8 × 12 | 9.6 / 1.61 | 10.9 / 1.61 | 24.0 / 1.69 | 34.3 / 1.72 |
| M | 32 × 32 | 14.3 / 1.62 | 11.4 / 1.61 | 29.6 / 1.69 | 68.4 / 1.77 |
| L | 256 × 256 | 26.2 / 1.72 | 18.8 / 1.66 | 113.5 / 2.06 | 2,378.0 / 7.31 |
| XL | 4,096 × 4,096 | 191.5 / 2.48 | 121.9 / 2.06 | 1,535.0 / 7.11 | 827,357.8 / 1,425.81 |

前三种入口逐块改写状态，使共享快照失效，代表稠密最坏情形；`loop-joined` 让各槽在入口分支各得一个构造点，回边合流后每槽有两个来源：

| 档位 | `dag-values-analyze` | `loop-values` | `loop-storage` | `loop-joined` |
|---|---:|---:|---:|---:|
| S | 10.2 / 1.61 | 11.5 / 1.61 | 13.0 / 1.61 | 48.6 / 1.73 |
| M | 17.9 / 1.67 | 22.1 / 1.67 | 28.4 / 1.72 | 143.9 / 1.83 |
| L | 35.8 / 1.77 | 58.9 / 1.81 | 90.1 / 1.94 | 5,156.4 / 7.45 |
| XL | 263.1 / 2.95 | 4,009.1 / 18.81 | 7,994.9 / 35.83 | 1,948,344.0 / 1,427.62 |

同一二进制在另一时段完整重跑一次，各格峰值 RSS 相差不超过 0.05 MiB，耗时高 1% 至 95%，例如 L 档 `loop-origins` 由 2.4 ms 变为 4.6 ms、`loop-joined` 由 5.2 ms 变为 6.3 ms。耗时明显受机器负载影响，跨提交对比须交替采样。两次测量中，覆盖现有语料的 S 至 L 档每个查询不超过约 6.3 ms 和 7.5 MiB。带回边的来源查询 `loop-origins`、`loop-joined` 增长最快：L 到 XL 的块 × 槽扩大 256 倍，耗时扩大约 350 至 380 倍，峰值 RSS 扩大约 190 倍，XL 约合每个块槽 89 字节。可用性状态每个块槽占 1 字节，并可在块间共享整张槽表；来源查询则为每个可达块保存一份 `BTreeMap<LocalId, Origins>`，只有多来源集合才共享。只有出现远超 L 档的可调用体，例如生成代码，才需要改动这一表示。

## 分析的理论依据

以下结论只描述当前实现。各条依据可在所列代码位置复核，或来自经典数据流框架。

- **可用性分析终止。** [`check_flow`](../../crates/lang-frontend-kernel/src/ownership.rs) 的每个块入口第一次收到前驱状态时直接复制，之后的合流只会把不一致的槽改成 `Maybe`（[`merge_slots`](../../crates/lang-frontend-kernel/src/ownership/slots.rs)）。首次到达算一次变化；此后值表与存储表的每个槽至多改变一次（从 `Empty` 或 `Present` 变为 `Maybe`），两张表合计 2S 次，S 为槽数。入口块初始即入队，之后的回边合流同样至多带来 2S 次变化。因此每个块入口至多改变 1 + 2S 次。[工作表](../../crates/lang-frontend-kernel/src/graph.rs)只在入口改变时重新入队，所以块转移总次数不超过 B(1 + 2S)，B 为可达块数。这是 Kildall 与 Kam–Ullman 单调框架的有限高度论证。
- **`Maybe` 合流的可靠性。** `Maybe` 表示到达路径之间不一致。移出和借用要求值为 `Present`，初始化与转移的目标要求值为 `Empty`，存储开闭要求精确的开或关。`Maybe` 在两类要求下都被拒绝，所以合流只会使判定更保守。替换赋值的源与目标同为 `Maybe` 时，逐槽状态不能证明存在两者同时为空的路径，此时另求路径见证。
- **来源分析终止。** [来源表](../../crates/lang-frontend-kernel/src/cleanup/origins.rs)的[合流](../../crates/lang-frontend-kernel/src/cleanup/uniform.rs)只增加持有者，每个持有者的构造点集合只增不减，`always_owned` 只会由真变为假。来源会随转移在槽间搬移，因此记 c 为能到达某槽的构造点数。每次入口变化至少新增一个持有者、一个构造点，或使一个 `always_owned` 变假，所以每个块入口的变化次数不超过各槽 c + 2 之和，同样有限。
- **合流逐槽，转移跨槽。** 两种状态都按槽号逐项合流，所以可以把三值编成两位位集，用按位运算合流。转移函数并非逐槽独立：`Transfer`、`BindOwn` 把源槽状态搬到目标槽，`ReplaceFrom` 的结果和路径见证同时依赖源与目标，来源分析也随移动搬运来源。只在使用某槽的位置传播该槽的稀疏求值不能直接成立，至少要沿转移链传播。借用检查的冲突只在同一局部内比较。两种改动目前都没有实现；上节测量表明，现有语料规模下没有必要。
- **全路径与标志计划。** [`cleanup::plan`](../../crates/lang-frontend-kernel/src/cleanup.rs) 枚举全部返回路径，路径数随串联分支指数增长，因此设 4,096 个路径前缀的预算，只作对照工具。`dag_flags`、`flow_flags` 与 rustc 的析构细化同类，为每个槽维护占用标志，块数和槽数均为多项式规模，是可推广的形式。
- **工作表次序。** 当前按入队先后处理。按逆后序处理通常需要更少的迭代，但没有对照测量。S 至 L 档的单次查询在微秒到毫秒级，此项暂不改动。

## Phase 2 宿主投影的覆盖

上节统计的是源码形状。本节统计这些函数中有多少能被现有 Phase 2 宿主投影成内核输入。[projection_coverage](../../scripts/loan_kernel/phase2_replay/examples/projection_coverage.rs) 对每个无 Error 诊断文件中的顶层具名函数，逐一尝试六种投影。被接受的输入立即交给对应内核入口：字段投影交给 `field_values::check`，其余交给 `ownership::check_flow`。宿主投影是测试代码，工具捕获其 panic 并单列计数。

在主干 `56306b5cb` 的源码上，从独立宿主目录运行 `cargo run --release --locked --offline --example projection_coverage -- <仓库>/crates,<仓库>/conformance,<仓库>/scripts,<仓库>/docs,<仓库>/editors`。739 个文件中 42 个带 Error 诊断，其余文件共有 2,357 个顶层函数。两次运行的输出逐字节相同，没有 panic。

| 投影 | 接受 | 内核结论 | 最常见的拒绝原因（函数数） |
|---|---:|---|---|
| `roots` | 5 | 全部通过 | 不是单形参块函数（1,527）；形参或返回不符合所选合同（579） |
| `scoped` | 2 | 全部通过 | 同上 |
| `counted` | 0 | — | 同上（1,527 / 603） |
| `whole_call` | 7 | 3 通过，3 例 `LOAN_CONFLICT`，1 例 `LOAN_IMMUTABLE` | 形参不是零个或一个 Boolean 守卫（1,128） |
| `whole_moves` | 6 | 3 通过，3 例 `MOVE_UNAVAILABLE` | 返回不是纯移动类型（1,721） |
| `field` | 25 | 19 例保留、2 例交付，3 例 L0131、1 例 L0132 | 不是返回 Unit 的函数（847）；不是单个 Own 根形参（602） |

至少被一种投影接受的函数共 45 个，约占 1.9%。另有 101 个函数所在文件在单文件名称解析时报错，71 个函数所在文件在类型检查时报错。投影只读取单个文件，不再细分这些错误的来源。

各投影都为固定差分样例编写，首先检查函数签名是否符合所选合同，例如恰有一个 Boolean 形参、返回 Unit 或纯移动类型。被拒绝的函数中，绝大多数在签名检查处就被拒绝，尚未进入函数体投影。因此，现有离线证据只覆盖专门构造的样例。要用真实语料验证内核，需要一个通用投影，把任意已通过 Phase 2 的函数体投影成内核输入，并把不支持的语句报告为范围外。

### 通用投影

[general_input](../../scripts/loan_kernel/phase2_replay/tests/general_input/mod.rs) 把任意已通过 Phase 2 的顶层非泛型块函数投影成内核输入。它覆盖直线代码、`if`、`when`、三种循环、`return`/`break`/`continue`、经 Phase 2 选定目标的直接调用与构造，以及局部声明。根级模型未表达的构造一律报告范围外，不静默丢弃：部分移出；跟踪槽以外的独占借用（字段、借用形参、Copyable 值）；`var` Copyable 局部以外的写入目标；表达式内的控制流与跳转；捕获跟踪值或在体内写入的 lambda；同一调用中后续操作数再触及已保留的根。移动专属形参与局部是跟踪槽；Copyable 值不进入内核。

`projection_coverage` 的 `general` 行对每个函数运行该投影，并把内核结论与 `analyze_basic_unit_ownership` 在该函数区间内的 Error 诊断逐函数对照。投影成功但无跟踪槽的函数若在前端有语义拒绝，也计为不一致。双方都拒绝时，再核对内核的主区间起点是否等于前端某条诊断的主区间起点。L0164、L0167、L0170 是前端自身的“不支持”诊断，单列为 `frontend_unsupported`；这三个码不出现在语义拒绝中这一点未逐码核实。

在主干 `27906537b` 的源码上，结果如下，两次运行的输出逐字节相同：

| 项 | 函数数 |
|---|---:|
| 投影成功且含跟踪槽，与前端对照 | 322（13.7%） |
| 其中双方接受 | 303 |
| 其中双方拒绝，主区间起点相同 | 18 / 18 |
| 其中前端报“不支持” | 1 |
| 其中结论不一致 | 0 |
| 投影成功但无跟踪槽，前端也接受 | 805（34.2%） |
| 投影 panic | 0 |

此前六种专用投影合计只接受 45 个函数（1.9%）。范围外原因中最多的是：Phase 2 未给出选定目标的调用（名称形式 370、成员形式 119），借用返回或表达式体函数（311），移动专属元素的 `for` 绑定（101）。按函数数，下一切片应先处理未选定目标的调用。

首轮独立复审发现：字段 `&` 被降为共享借用，借用形参上的独占借用和成员写入被当作读取，因而前端拒绝的写法会被内核接受。现有语料恰好没有这些写法，所以对照结果仍是 0 不一致。回归复审又发现 Copyable 值上的独占借用会丢失可变性与同一调用内的别名冲突（L0134、L0135），语料中还有一例 lambda 可变捕获的冲突。修正后，这些写法一律报告范围外，[general](../../scripts/loan_kernel/phase2_replay/tests/general.rs) 中的反例回归在去掉对应规则时失败。语料对照只能证明“已覆盖写法上一致”，不能证明投影可靠；新增覆盖的写法须先有反例回归。

### 第二切片：内建操作

首个切片的范围外原因中，最多的是 Phase 2 未给出一般调用事实的调用。逐名统计后，它们几乎都是内建操作：`mutableMapOf` 等容器与 Map 构造、`clone`，以及随后的 Map 与顺序容器操作。Phase 2 为这些操作另有专用事实（`container_construction`、`map_put`、`container_append`、`string_operation`、`rc_operation` 等），只给出 receiver 与实参表达式，参数模式由 Guide 规定。

投影按以下契约给出模式，见 `intrinsic_operands`：

| 操作 | receiver | 实参 | 依据 |
|---|---|---|---|
| `arrayOf`、`listOf`、`mutableListOf`、运行时长度构造 | — | 取 Phase 2 的 `parameter_modes` | Guide 12「封闭的构造操作」 |
| `mapOf()`、`mutableMapOf()` | — | 无 | Guide 12「`Map` / `MutableMap`」 |
| `put(key, value)`，含 `map[key] = value` | Inout | key、value 为 Value | 同上 |
| `get(key)`、`contains(key)` | Borrow | key 为 Borrow | 同上 |
| `remove(key)` | Inout | key 为 Borrow | 同上 |
| `add`、`insertAt`、`clear`、`removeAt`、`removeFirst`、`removeLast` | Inout | 元素为 Value，下标为 Borrow | Guide 12 |
| `String.clone()`、`Rc.share()` | Borrow | 无 | Guide 13 |

语法实参必须与事实中的实参按源码顺序逐一对应，否则报告范围外。元素下标 `l[i]` 作为借用实参时，借用整个容器根。普通 `class` 的 `val` handle 可以调用 Inout method（Guide 08），而内核的 Inout 要求可变根，因此用户方法上的这类 receiver 报告范围外；内建容器的 Inout receiver 仍要求可变 place，由内核按 `LOAN_IMMUTABLE` 拒绝，与前端 L0134 一致。`requireValue`、`withValue` 等借用返回或带回调的操作、`Rc` 的 `value`、顺序容器的下标赋值仍在范围外。

同一主干源码上的结果：

| 项 | 首个切片 | 第二切片 |
|---|---:|---:|
| 含跟踪槽，与前端对照 | 322（13.7%） | 548（23.2%） |
| 其中双方接受 / 双方拒绝 | 303 / 18 | 529 / 18 |
| 结论不一致 | 0 | 0 |
| 无跟踪槽，前端也接受 | 805 | 855（36.3%） |

新增模式的反例都先在仓库外与前端诊断逐例对照，再写入 [general](../../scripts/loan_kernel/phase2_replay/tests/general.rs)。独立复审发现，借用实参中的元素下标会丢掉对容器根的借用：`f(l[0], l.removeAt(0))` 被前端以 L0135 拒绝，内核却接受。这个缺陷在首个切片中已经存在，只是容器操作可以投影后才容易触发；修正后该写法报告范围外，`both(l[0], &l)` 由双方以相同主区间拒绝。另有一处已知的过严：`f(l.size, &l)` 中成员读取被投影为共享借用，与随后的独占借用冲突，前端则接受。这只会误拒，不会放过错误程序。

剩余范围外原因中最多的是：借用返回或表达式体函数（311），移动专属元素的 `for` 绑定（138），未覆盖的成员调用（88），借用局部（71）。

### 第三切片：表达式体与其余内建调用

第二切片之后，“不是无借用返回的块体函数”这一原因细分为：表达式体 164 个，借用返回 143 个，无函数体 4 个。未选定目标的成员调用中，`consume` 有 82 个，整数转换 `toLong` 等有 70 余个。本切片覆盖：

- 表达式体 `fun f(...) = expression` 按只含 `return expression` 的块投影；借用返回与无函数体仍报告范围外。
- `MutableMap.consume()` 整体移交 receiver，按 Value 投影。Guide 12 规定 receiver 只能是 owned 本地根 `val`/`var`，所以 receiver 必须解析到函数体内声明的跟踪局部；形参、字段与临时 receiver 由前端拒绝（L0130、L0132），投影报告范围外。
- 整数转换与按位取反只对 Copyable 整数 receiver 求值一次（Guide 04），按值复制投影。receiver 是跟踪值的字段时，读取沿用字段名上的诊断位置。
- 容器与 Map 的内建 `size` 不是字段，读取已移出的容器时诊断标在 receiver 上，与前端一致。

独立复审又发现一类首个切片就存在的静默丢失：`!!` 与 `?:` 在值位置移出左操作数，投影却把它们当作读取，`P(r!!, r!!)` 与 `take(r ?: R(1))` 两次使用都被内核接受，前端报 L0131。现在这两种运算符出现在按值交付、赋值右侧、声明初值或返回位置且触及跟踪值时，一律报告范围外。

同一主干源码上的结果：

| 项 | 第二切片 | 第三切片 |
|---|---:|---:|
| 含跟踪槽，与前端对照 | 548（23.2%） | 629（26.7%） |
| 其中双方接受 / 双方拒绝 | 529 / 18 | 610 / 18 |
| 结论不一致 | 0 | 0 |
| 无跟踪槽，前端也接受 | 857 | 1,012（42.9%） |

三个切片的复审各自找到了语料没有暴露的“前端拒绝、内核接受”。每条新规则都有经前端核对的回归，并做过变异检查。剩余范围外原因中最多的是：借用返回函数（143），移动专属元素的 `for` 绑定（139），借用局部（71），表达式内的控制流（35）。前三类都需要内核表达借用来源或循环绑定的借用，不再是投影层的简单扩展。设计见[离线所有权内核的跨语句借用](offline-kernel-persistent-borrows.md)。

### 跨语句借用 P1：借用返回函数体

按[跨语句借用](offline-kernel-persistent-borrows.md)的 P1，借用返回函数 `: borrow T from p` 进入通用投影，内核不变，见 [borrow_return](../../crates/lang-frontend/src/ownership_checking/kernel_projection/borrow_return.rs)。来源合同（L0162、L0164）由前端判定，根级内核不表达，所以投影只承认前端可证明来源的写法的一个子集，返回值投影为对来源的共享读取：

- 来源必须是 Borrow 模式的具名形参。receiver、Inout 与 Own 来源，以及新 carrier 结果，报告范围外。
- 返回值的类型必须等于声明的结果类型；不相等就需要可空转换，前端拒绝。
- 返回值是根恰为该形参的名称或字段链，或把这样的字段链原样交给被调函数 `from` 位置的单层借用调用。元素下标、内建 `size`、调用结果的成员、遮蔽形参的同名局部、借用局部、嵌套借用调用与表达式内控制流都报告范围外。

独立复审发现了一个首个切片就有的缺口：投影把借用调用的结果当作新值。`val x = view(h)` 与 `take(view(h))`（L0163），以及借用返回函数体内对借用调用的其他用途（L0164），都被内核接受。修正后，调用事实为借用或 carrier 结果的调用，只在两处可以投影：

- 上述已证明来源的返回调用。
- 借用调用结果直接作一般调用的 Borrow 实参，且满足前端准入条件（`borrow_call_argument` 与 `AdmissionIndex::allows`）的一个保守子集。投影先求值该调用，再把来源根作为外层调用的共享借用保留到调用结束，与字段实参相同。因此 `both(view(h), h)` 在后一个 `h` 上报冲突，与前端的 L0135 一致。

这个子集是后两轮复审逐步收紧出来的，它要求：

- 整个函数没有 `if`、`when`、`return`、二元运算与循环。前端以包含调用的最内层函数为准，投影按整个顶层函数判断，只会更严。
- 外层调用没有 receiver，结果为 owned，且指向源码声明，不是内建操作或函数值。
- 外层调用内没有 `!!`、一元负号或 Nothing 类型的表达式。
- 实参类型等于形参类型，不需要转换。
- 内层调用指向源码声明，没有 receiver 与 Inout 实参，`from` 位置的实参是字段链，其根不是 Inout 形参。

第二轮复审发现内建操作的 receiver 与 key（`vs(h).clone()`、`m.get(vs(h))`）和方法调用实参被放行。第三轮发现最初只看外层调用位置，非直线函数中的借用实参被放行（`look(vr(h)); return`）。还发现被整体跳过的表达式 `if` 与 lambda 中的借用调用逃过了检查，现在这些子树中只要有借用结果调用，就报告范围外。第四轮发现三处遗漏：外层调用自身返回借用（`look(pk(h, vr(k)))`）、来源根为 Inout 形参，以及作字段或下标实参时下标中的借用调用（`lookI(h.l[vn(n)])`）。`two(view(h), view(h))` 会触发“后续操作数再触及已保留的根”，同样报告范围外；前端接受这种写法，所以这里偏严。

同一主干源码上的结果，两次运行的输出逐字节相同，没有 panic：

| 项 | 第三切片 | P1 |
|---|---:|---:|
| 含跟踪槽，与前端对照 | 629（26.7%） | 646（27.4%） |
| 其中双方接受 / 双方拒绝 | 610 / 18 | 628 / 18 |
| 结论不一致 | 0 | 0 |
| 无跟踪槽，前端也接受 | 1,012 | 1,111（47.1%） |

借用返回函数中，`borrowed result without a proven source` 剩 5 个，Inout 来源 1 个。修正借用调用缺口时，原先已对照的 41 个普通函数一度退出范围，全部是借用调用结果作 Borrow 实参的夹具，此前的结论只是碰巧一致。借用实参规则收回了其中 36 个；剩余 5 个中，3 个是 `borrow val` 的初值，留给 P2。新规则的反例都先与前端逐例核对，再写入 [general](../../scripts/loan_kernel/phase2_replay/tests/general.rs)。每条规则都做了变异检查，当前 21 条变异中的每一条都会让测试失败。四轮复审和本切片的全部探针共 267 个文件，在范围内的 75 个与前端的结论和主区间全部一致。第五轮复审没有发现新的静默丢失，只发现一处首个切片就有的主区间差异：跟踪槽的字段直接作调用实参且根已移出时（`takeh(h); look(h.r)`），前端把 L0131 标在字段名上，内核标在整个 `h.r` 上。两边结论相同，语料中没有出现这种写法，留待后续切片处理。

### 跨语句借用 P2：借用局部

按[跨语句借用](offline-kernel-persistent-borrows.md)的 P2，内核新增借用局部，测试宿主把 `borrow val` 投影过去，仍不接入生产。

内核见 [borrows](../../crates/lang-frontend-kernel/src/ownership/borrows.rs)：

- `BorrowOpen { borrow, source }` 建立对根 `source` 的 shared 借用，要求根可用，否则报告 `LOAN_UNAVAILABLE`；`BorrowUse` 要求借用仍被持有；`BorrowClose` 结束持有。
- 持有表与可用性表同构，合流取上界。根上有持有或可能持有的借用时，对根的移动、交付、替换、Own 或 Inout 实参与关闭存储报告 `LOAN_CONFLICT`，主区间是冲突访问，label 是开启区间。
- 宿主错误（重复开启、未持有时读取或关闭、带着持有返回、编号不稠密）为 `Invalid`。合法输入到不了 `Maybe` 持有状态：在它之后的读取、关闭或返回都是宿主错误。
- 只有 `check_flow` 支持借用局部，其余分析入口报告范围外；不含这些操作的输入行为不变。

与 proposal 的两处差别：派生借用由宿主折算到同一根，并对父借用发出一次 `BorrowUse`，内核不需要借用到借用的边；借用局部作 Own 或 Inout 实参（前端 L0133）由宿主报告范围外，未单列 `BORROW_MOVE`。

宿主见 [borrow_local](../../crates/lang-frontend/src/ownership_checking/kernel_projection/borrow_local.rs)：

- 初值只承认字段链（根为跟踪槽、Borrow 形参或另一借用局部）与指向源码声明、无 receiver、无 Inout 实参的借用调用。借用调用的来源区间取调用末尾：同一调用先借出来源再交付它时，前端只报冲突（语料 `overlap_owned_after_borrow`）。
- 对借用局部的读取与 Borrow 实参投影为 `BorrowUse`。移出借用局部、需要类型转换的初值、循环体内的声明（前端 L0164）与 lambda 捕获报告范围外。以 Borrow 形参为根的借用局部不产生内核操作。
- 终止点按前端 `StraightLineBorrowUses`：本块全部语句在直线白名单内时，在最后一次提到借用局部或其派生借用的语句之后关闭；否则在作用域的每个出口关闭，`return` 在返回值交付之后关闭。白名单取前端清单的真子集，不含 `?:`、lambda、callable reference、解构与 `closed_if` 等例外，判定过窄只会使内核更严。已知一例：可复制的 `?:` 前端算作直线，宿主不算，内核更严。

开工前补了 proposal 要求的探针。Guide 不允许裸块（L0030），`if`/`when` 的控制块与函数体遵循同一规则：块内全是直线语句时在最后使用后结束，块内任一 `if`、`when`、循环、`return` 或 `&&` 使借用持有到作用域退出，与这条语句在借用之前还是之后无关；循环体内（含嵌套在 `if` 中）的声明前端报 L0164。这些探针与 proposal 表中的 b1–b3、c1–c4、p_n1、p_s4、p_t2、p_n6 共 55 例，与前端逐例核对后写入 [general_borrow_locals](../../scripts/loan_kernel/phase2_replay/tests/general_borrow_locals.rs)，结论与主区间偏移全部一致。内核另有 [borrow_locals](../../crates/lang-frontend-kernel/tests/borrow_locals.rs) 的 12 个单元测试。

两轮新上下文复审。第一轮发现一处主干已有的缺口：lambda 只要不触及外层跟踪值就被整体跳过，体内局部的所有权错误（L0131、L0135）被内核接受；现在 lambda 体内出现移动专属类型的名称就报告范围外。第二轮没有发现静默丢失（另核对了语料中 70 个含 `borrow val` 的文件、269 个函数），只发现内核未给借用编号设上界，手写的越界编号会 panic；现在编号不小于语句总数即为 `Invalid`。

已知主区间差异：持有期间对根赋值（`k = h`）时，前端把 L0135 标在目标名上，内核标在整条赋值上；结论相同，语料中没有出现。

同一主干源码上的结果，两次运行的输出逐字节相同，没有 panic：

| 项 | P1 | P2 |
|---|---:|---:|
| 含跟踪槽，与前端对照 | 646（27.4%） | 709（30.1%） |
| 其中双方接受 / 双方拒绝 | 628 / 18 | 682 / 27 |
| 结论不一致 / 主区间不一致 | 0 / 0 | 0 / 0 |
| 无跟踪槽，前端也接受 | 1,111 | 1,112（47.2%） |

变异检查：内核 18 条全部被测出。宿主 21 条中 19 条被测出；存活的两条中，派生借用对父借用的 `BorrowUse` 只防宿主自身错误，在正确宿主上不改变结论；借用调用初值的“无 receiver”条件只是保守，放开后方法形式的借用调用与前端一致，未扩展。

### 跨语句借用 P3：借用式 `for`

按[跨语句借用](offline-kernel-persistent-borrows.md)的 P3 与 Guide 12 §37，测试宿主把借用式 `for` 投影到 P2 的借用局部上，仍不接入生产。宿主见 [borrow_for](../../crates/lang-frontend/src/ownership_checking/kernel_projection/borrow_for.rs)：

- 具名 owned source（跟踪槽或以它为根的字段链）求值后开启隐藏借用，覆盖循环体与回边。正常耗尽经单独的块关闭；`break` 在本轮作用域清理之后关闭；`return` 在返回值交付之后关闭；`continue` 保留。两条离开路径因此不会重复关闭。
- source 为借用局部时只发出一次 `BorrowUse`：它所在块含 `for`，不是直线块，本就持有到作用域退出。Borrow/Inout 形参不可移动，不建借用。
- 调用与非 `?:` 二元运算（含 Range）交出新值，由隐藏 owner 承接，没有别名，只需求值。下标、`?:`、`if` 表达式与非字段成员的 source 是已有 place 或会移动操作数，报告范围外。
- 移动专属的元素与解构分量按借用值处理：可读取、可作 Borrow 实参；交付、独占借用或初始化 owned 局部（前端 L0133、L0134）报告范围外。source 借用已在整个循环体保护根，元素不需要单独的内核借用。`_` binding 与 `(_, b)` 中的 `_` 不引入名称，直接跳过。

这一切片同时修正了主干已有的缺口：此前 Copyable 元素的循环只在开头读一次 source，循环体内移动 source 后 `break` 或 `return`（前端 L0135）被内核接受。

内核改动一处：与持有中借用冲突的访问被拒绝后视为未发生。此前冲突的移动照常执行，嵌套循环在下一轮重新借用时，在更早的位置派生 `LOAN_UNAVAILABLE`，掩盖真正的冲突。作用域结束是结构事实，`StorageDead` 照常执行。前端只跳过冲突的那个操作数，内核跳过整条语句，因此同一调用中其余 own 实参的移动随之丢失：`two(k, l)` 中 `l` 冲突时，前端随后还对 `take(k)` 报 L0131，内核不报。判定与首个诊断不受影响，复审未能构造出首个诊断不同的例子。

开工前补了 proposal 要求的 f1–f4、c6 与关闭顺序的探针（嵌套循环的内层 `break`、`continue`、`return`，`while` 中嵌 `for`，Map 分量，字段链与 temporary source），连同复审后补的 `_` binding，共 45 例，与前端逐例核对后写入 [general_borrow_for](../../scripts/loan_kernel/phase2_replay/tests/general_borrow_for.rs)，结论与主区间偏移全部一致；另有 9 例范围外回归。

一轮新上下文复审，把约 110 个探针同时交给前端与宿主，没有发现“前端拒绝、内核接受”：前端拒绝的样例，内核要么拒绝且码与主区间起点一致，要么报告范围外。复审核查了 source 借用在正常耗尽、`break`、`continue`、`return`、嵌套循环与 `while` 中的开闭，体内对 source、父根、`var` source 与 `MutableList` 的冲突访问，temporary source，借用元素与分量的各种逃逸，以及 Copyable 元素循环的修正。它确认了两处非静默问题：上一段的整条语句跳过，以及 `_` binding 被报告范围外（已放开）。`for` 的控制体不能直接写在 `when` 分支的表达式位置，相应探针不成立。

已知主区间差异（主干已有，不限于 `for`）：循环中先读后移时，前端把第二轮的 L0131 标在再次移动处，内核按区间取首错，标在更早的读取处。

主干 `ef98e6102` 的同一份源码（2,488 个函数）上分别运行 P2 与 P3 宿主，两次运行的输出逐字节相同，没有 panic。语料比 P2 小节多，两列都按新语料重跑：

| 项 | P2 | P3 |
|---|---:|---:|
| 含跟踪槽，与前端对照 | 716（28.8%） | 821（33.0%） |
| 其中双方接受 / 双方拒绝 | 689 / 27 | 793 / 28 |
| 结论不一致 / 主区间不一致 | 0 / 0 | 0 / 0 |
| 无跟踪槽，前端也接受 | 1,127 | 1,166（46.9%） |

变异检查：内核新增 3 条，连同 P2 的 18 条全部被测出。宿主 9 条中 7 条被测出；存活的两条中，借用局部作 source 时的 `BorrowUse` 只防宿主自身错误，非字段成员 source 的检查是防御性的（语言中没有可迭代的非字段成员）。

### 第四切片：短路运算的右操作数

P3 之后，`&&`、`||` 的右操作数触及跟踪值是通用投影范围外原因的第四位（27 个函数），多为条件中读取 Map、List 的 `size` 或调用 `get`。测试宿主现在把右操作数投影为条件分支：左操作数求值后 `Branch(右操作数, 汇合)`，右操作数在单独的块中求值后汇合，结果是 Boolean，不跟踪。内核与生产均不改动。

开工前用前端核对了 42 例，确认它对短路运算按路径合流：右操作数中的移动在汇合后是“可能已移动”，之后的使用报 L0131；前端不按条件真假细分路径，`if (c && takeb(h)) { take(h) }` 的 then 分支同样报 L0131。含 `&&` 的块不是直线块，借用局部持有到作用域退出（P2）；`for` 体内的右操作数移动 source 报 L0135（P3）。这些例子写入 [general_short_circuit](../../scripts/loan_kernel/phase2_replay/tests/general_short_circuit.rs)，35 例结论与主区间偏移全部一致，另有 12 例范围外回归。

`?:` 仍报告范围外。探针显示，`look(h ?: k)` 之后再 `take(k)`，前端报 L0131：`?:` 即使出现在 Borrow 实参位置也会移出被选中的臂，只投影读取会静默接受。

一轮新上下文复审（约 90 例前端对照）发现一处主干已有的静默丢失，本切片使它扩大：`!!` 的操作数与 `?:` 的左臂在读取位置（成员 receiver、Borrow 实参、条件、字符串插值）同样被前端移出，宿主此前按读取投影，`look(h!!); lookn(h)` 被内核接受而前端报 L0131。短路切片把右操作数纳入投影后，`c && h!!.id > 0` 一类写法也从范围外变成静默接受。修正后，`!!` 的操作数或 `?:` 的任一臂触及跟踪值即报告范围外，8 例反例写入同一回归。复审另记一处反向差异：前端按常量规划短路（`false && takeb(h)` 之后仍可用），内核按两条路径合流，更严，可见。

同一主干源码上（`ef98e6102`，2,488 个函数）的结果，两次运行的输出逐字节相同，没有 panic：

| 项 | P3 | 第四切片 |
|---|---:|---:|
| 含跟踪槽，与前端对照 | 821（33.0%） | 848（34.1%） |
| 其中双方接受 / 双方拒绝 | 793 / 28 | 820 / 28 |
| 结论不一致 / 主区间不一致 | 0 / 0 | 0 / 0 |

变异检查 5 条：去掉右操作数、去掉 `?:` 规则、去掉 `!!` 规则、去掉 `?:` 左臂检查均被测出；把右操作数改为无条件求值时测试仍通过。前端按路径合流，“可能已移动”与“已移动”在后续使用时都被拒绝，两种投影在判定上等价，条件分支只是更忠实的模型。

### 第五切片：`if`/`when` 的结果值

“表达式内控制流”此前一律报告范围外（38 个函数），其中约三分之一是不含跳转的值位置 `if`/`when`。前端 `control_result_usage` 按控制表达式的类型决定各臂尾值的用途：类型移动专属时尾值被移出，否则只被读取，**语句位置也一样**。测试宿主此前在语句位置把臂尾一律当作读取，所以主干上 `if (d) h else R(1); take(h)` 与循环中的同形写法被内核接受，而前端报 L0131。语句位置的 `when` 若类型不是移动专属，同形写法前端接受，与这条规则一致。

测试宿主现在按 Phase 2 的表达式类型（`copyability`）处理臂尾：移动专属时，臂的末尾表达式语句在本臂作用域关闭之前移出，跳转与嵌套的 `if`/`when` 仍按语句处理；否则与普通控制体相同。值位置不含跳转的 `if`/`when` 复用同一套建块，结果按新值交给使用方。以下仍报告范围外：

- 值位置含 `return`、`break`、`continue`（已由第六切片纳入）。
- 臂内有借用结果调用（沿用原规则）、尾值为借用形参、借用局部、借用元素（L0133）或字段（L0132），以及同一调用中再触及已保留的根。

探针 71 例与前端逐例核对：进入范围的 54 例结论与主区间偏移全部一致，其中 53 例有跟踪槽，写入 [general_control_results](../../scripts/loan_kernel/phase2_replay/tests/general_control_results.rs)，另有 17 例范围外回归。覆盖语句级与值位置、else-if 链、嵌套 `when`、带 subject 的智能转换、臂内借用局部与 `for`、调用实参、`while` 条件、字符串插值与成员 receiver。`general` 中原来断言“值位置 `if` 范围外”的一例改为含跳转的写法。

同一主干源码上（`ef98e6102`，2,488 个函数）的结果，两次运行的输出逐字节相同，没有 panic：

| 项 | 第四切片 | 第五切片 |
|---|---:|---:|
| 含跟踪槽，与前端对照 | 848（34.1%） | 856（34.4%） |
| 其中双方接受 / 双方拒绝 | 820 / 28 | 828 / 28 |
| 结论不一致 / 主区间不一致 | 0 / 0 | 0 / 0 |
| 无跟踪槽，前端也接受 | 1,166 | 1,175（47.2%） |

变异检查 3 条全部被测出：臂尾永不移出、臂尾总是移出、值位置放开跳转（第六切片之前）。

一轮新上下文复审（约 150 例前端对照）没有在本切片与 `!!`/`?:` 修正中发现新的“前端拒绝、内核接受”，但确认了一处主干已有、正落在臂尾移出路径上的静默丢失：从临时值（调用、构造、控制表达式的结果）中移出移动专属字段或元素，前端报 L0132、L0136，宿主此前只在根是跟踪值时报告范围外，`take(mkh().r); take(h)`、`if (d) mkh().r else R(1)` 被内核接受。现在消费位置上移动专属的成员或下标一律报告范围外，6 例反例写入回归；语料中无跟踪槽的一档因此少 1 个函数。复审另记两处前端自身的问题：`val a = h as R; val b = h` 被前端接受（`as` 的操作数按读取处理），`if (d) h as R else R(1)` 使前端所有权阶段返回内部错误；宿主对两者都报告范围外。

### 第六切片：值位置的跳转

第五切片之后，“表达式内控制流”剩下 21 个函数，都是值位置 `if`/`when` 中的 `return`、`break`、`continue`，多为 `enclose(Outer(), accept(Prefix(), when (s) { null -> 7; else -> return }))` 一类的析构与提前退出夹具。难点在外层调用只求值了部分实参时离开。前端探针（36 例）显示：

- 跳转前已求值的 own 实参视为被取走：`two(k, if (d) { continue } else { true }); k = R(1)` 的下一轮，前端对 `k` 报 L0131；`break` 之后再用 `k` 同样报 L0131。嵌套调用与构造中的实参（`mk2(k, …)`、`Holder(k, …)`）也一样。
- Borrow、Inout 实参，以及跳转之后才求值的实参不受影响（`three(k, …, m)` 只报 `k`）。
- 臂内嵌套循环的 `break`、`continue` 只离开该循环，不影响外层调用的实参。

测试宿主为每个正在求值实参的调用记录创建时的循环层数与已求值的 own 跟踪实参。`return` 在交付返回值之前取走全部记录；`break`、`continue` 只取走在目标循环内开始的调用的记录，然后照常关闭作用域与借用。`?` 传播仍报告范围外。

35 例结论与主区间偏移与前端一致，另有 2 例由第五切片的范围外回归移入，写入 [general_control_jumps](../../scripts/loan_kernel/phase2_replay/tests/general_control_jumps.rs)。`return m` 再触及同一调用已保留的 `m`（前端 L0131）沿用“后续操作数触及已保留的根”，报告范围外。`general` 中值位置跳转的范围外断言随之删除。

同一主干源码上的结果（第六切片一列含上述部分移出修正），两次运行的输出逐字节相同，没有 panic：

| 项 | 第五切片 | 第六切片 |
|---|---:|---:|
| 含跟踪槽，与前端对照 | 856（34.4%） | 869（34.9%） |
| 其中双方接受 / 双方拒绝 | 828 / 28 | 841 / 28 |
| 结论不一致 / 主区间不一致 | 0 / 0 | 0 / 0 |
| 无跟踪槽，前端也接受 | 1,175 | 1,181（47.5%） |

“表达式内控制流”与“短路操作数”两类原因已从范围外列表中消失。变异检查 3 条全部被测出：跳转时不取走实参、不按循环层数过滤、Borrow 实参也被取走。

一轮新上下文复审（约 100 例前端对照）确认取走规则在 Own、构造、命名重排、`listOf`、嵌套调用、Borrow 与 Inout 实参、`&&` 右操作数、插值、嵌套循环与 P2/P3 关闭次序上与前端一致，另发现两处主干已有的静默丢失：

- `!!` 包住临时值的移动专属字段或元素（`take(mkn().r!!)`、`look(mkl()[0]!!)`）时，前端报 L0132、L0136，内核接受：`!!` 的检查只看是否触及跟踪值，挡住了里层的部分移出检查。现在 `!!` 的操作数若是移动专属的成员或元素即报告范围外，读取位置也一样。
- Borrow 实参的字段或下标链不逐项投影，下标中的跳转被忽略：`look(h.l[if (d) { break } else { 0 }])` 之后前端对 `k` 报 L0131，内核接受。现在下标含跳转即报告范围外。

8 例反例写入回归，两条规则的变异均被测出，语料结果不变。`expr.rs` 随后达到 932 行，接近尺寸护栏；控制流部分（`if`/`when` 建块、臂尾结果、跳转取走实参）已按职责移入 [control](../../crates/lang-frontend/src/ownership_checking/kernel_projection/control.rs)，拆分前后测试与语料输出逐字节相同。

### 带标准源码的编译单元

单文件宿主不登记标准源码：引用 `Pair`、`Path`、文本函数的文件在名称阶段就失败（多为 L0080），标准库自身的文件也无法单独分析。语料中这类原因有 181 个函数，是最大的一类范围外原因。

测试宿主新增 [standard](../../scripts/loan_kernel/phase2_replay/tests/host/standard.rs)，复刻 CLI `append_standard_sources` 的装配：用户文件按单文件入口登记为 `single` 根下的“包路径/文件名”，随后依次追加并授权 8 份标准源码，text 之后由前端追加 display。宿主不依赖 `lang-cli`（[workspace_boundaries](../../scripts/loan_kernel/rust/tests/workspace_boundaries.py) 不变），清单靠测试与 CLI 常量及 `lang-std/koven` 目录逐项比对，任何一边增删都会失败。文件内容与某份标准源码相同时，单元只含标准源码，被分析的就是那一份，避免重复登记。

语料统计对每个文件先按单文件分析；名称或类型阶段失败时，或文件本身就是标准源码时，改用带标准源码的单元。投影与前端对照总在同一个单元上进行，前端诊断只取被分析文件的。单文件能通过的文件不改用标准单元：实验中有 8 个文件加上标准源码后反而因重名失败。

[general_standard](../../scripts/loan_kernel/phase2_replay/tests/general_standard.rs) 覆盖清单比对、两例只有带标准源码才可对照的 `Pair` 写法（结论与主区间偏移与前端一致），以及标准源码自身的 `buildString`。两条变异（去掉 `Pair` 的授权、不识别标准源码自身）均被测出。

同一主干源码上的结果（39 个文件改用标准单元），两次运行的输出逐字节相同，没有 panic：

| 项 | 第六切片 | 标准单元 |
|---|---:|---:|
| 含跟踪槽，与前端对照 | 869（34.9%） | 884（35.5%） |
| 其中双方接受 / 双方拒绝 | 841 / 28 | 856 / 28 |
| 结论不一致 / 主区间不一致 | 0 / 0 | 0 / 0 |
| 无跟踪槽，前端也接受 | 1,181 | 1,245（50.0%） |

“源码诊断”从 181 降到 56，“类型诊断”从 81 降到 47。剩下的多是有意失败的语法与名称夹具、编辑器语料，以及约 8 个真正的多文件项目文件；后者需要复刻项目清单与源码发现，收益小，暂不做。标准库自身大多因函数重载（同名多个声明）或泛型报告范围外，只有 `buildString` 进入对照。

新上下文复审逐项核对了源码次序、授权调用、根名与逻辑路径，以及前端诊断按源码过滤与单元选择，没有发现投影与前端用了不同单元，也没有发现“前端拒绝、内核接受”的路径。复审指出并已修正：display 未被识别为标准源码自身（现与清单中的 8 份同样处理）；清单测试只比对 CLI 常量的声明次序，现在改为比对 CLI 实际的登记调用次序与宿主实际装配的次序，display 的位置一并核对（变异已能测出）；补充一例需要 `import koven.io.Path` 的写法。已知局限：

- 只有单文件分析失败的文件才改用 CLI 单元，其余文件仍按单文件分析，统计并非全部按 CLI 单元得出；宿主也不检查包路径与目录是否一致，CLI 会拒绝的文件宿主仍分析。
- path 源码的名称授权只影响 `path.ko` 内部对 Text 字节原语的绑定，现有用例观察不到，漏掉它不会被测试发现。
- 其余只统计接受数的旧投影在这些文件上仍按单文件分析，接受数偏低，不影响对照。

### Inout 形参

Guide 10 规定 `Inout T` 形参是调用者已初始化 place 的独占绑定：可以读取、再借用、以完整新值替换，但不得移出（L0133），因此函数体内它总是持有完整的值，不需要额外的出口义务。原先宿主把 Inout 形参与 Borrow 形参一样当作不跟踪的借用，对它赋值或 `&` 再借用都报告范围外。

现在 MoveOnly 的 Inout 形参投影为入口已初始化、可变、不由本函数析构的根槽：赋值用 `ReplaceFresh`、`ReplaceFrom`，`&p` 与 Inout receiver 是可变根上的独占实参，与借用局部或同一调用中其他实参的冲突由内核现有的借用检查判定。宿主在发出操作的唯一入口检查：任何移出该槽的操作（`Move`、`Transfer`、`ReplaceFrom` 的来源、`CallUnit` 的 Own 实参）都使整个函数报告范围外，对应前端的 L0133。内核不改动。

26 例前端探针全部一致，写入 [general_inout](../../scripts/loan_kernel/phase2_replay/tests/general_inout.rs)：11 例双方接受，6 例拒绝（L0131、L0135）的码与主区间偏移相同，7 例 L0133、L0134 报告范围外。三条变异（不记录移出、槽不可变、入口不初始化）均被测出。

同一主干源码上的结果，两次运行的输出逐字节相同，没有 panic：

| 项 | 标准单元 | Inout 形参 |
|---|---:|---:|
| 含跟踪槽，与前端对照 | 884（35.5%） | 904（36.3%） |
| 其中双方接受 / 双方拒绝 | 856 / 28 | 876 / 28 |
| 结论不一致 / 主区间不一致 | 0 / 0 | 0 / 0 |
| 无跟踪槽，前端也接受 | 1,245 | 1,238（49.8%） |

“对借用形参赋值”从范围外原因中消失，“未跟踪 place 的独占借用”从 17 降到 12；剩下的是字段或 Copyable 值的独占借用（`&h.right`、`bump(&n)`），需要字段级的独占检查。

### 泛型函数

原先宿主对带类型参数的函数一律报告范围外（23 个函数），资源性未定的移动专属类型（4 个）也报告范围外。前端析构规划（`is_asap_owner`）对资源性未定的类型不按 ASAP 析构，即按词法资源处理；内核的移动与借用判定（`check_flow`）对 `PureMoveOnly` 与 `LexicalResource` 完全相同。因此现在通用投影把资源性未定的移动专属类型（类型参数、含类型参数的类型、接口）记为 `LexicalResource`，结论只取决于类型是否 Copyable：无约束的 `T` 是移动专属，`T : Copyable` 不跟踪。这条映射只在通用投影内（`Builder::class_of`），其余投影共用的 `host::type_class` 不变。

20 例前端探针全部一致，写入 [general_generics](../../scripts/loan_kernel/phase2_replay/tests/general_generics.rs)：重复移出、移出后读取、条件移出、循环中移出、`listOf` 移入、多个类型参数、Inout 形参、借用式 `for`、借用局部，以及 `T : Copyable` 不跟踪、从 Borrow 形参移出（L0133）仍报告范围外。把未定资源性的类型映射为 Copyable 的变异被测出；映射为 `PureMoveOnly` 与内核判定等价，不构成变异。

同一主干源码上的结果，两次运行的输出逐字节相同，没有 panic：

| 项 | Inout 形参 | 泛型函数 |
|---|---:|---:|
| 含跟踪槽，与前端对照 | 904（36.3%） | 917（36.9%） |
| 其中双方接受 / 双方拒绝 | 876 / 28 | 889 / 28 |
| 结论不一致 / 主区间不一致 | 0 / 0 | 0 / 0 |
| 无跟踪槽，前端也接受 | 1,238 | 1,249（50.2%） |

“泛型函数”与“资源分类未定”两类原因已从范围外列表中消失。

一轮新上下文复审（Inout 约 110 例、泛型约 80 例前端对照）没有发现这两个切片引入的问题，另发现：

- 主干已有的静默丢失：以名称调用被跟踪的函数值（`runo(g); g()`）时，宿主跳过名称 callee，不发出读取，前端报 L0131 而内核接受；泛型切片把它带到了泛型函数（`runo2(g); g(x)`）。现在 callee 名称解析到跟踪槽或借用局部时按读取投影，8 例写入 [general_callee](../../scripts/loan_kernel/phase2_replay/tests/general_callee.rs)，去掉该读取的变异被测出。
- 宿主会交给内核非法输入：移入可空类型的局部（`val y: R? = x`，前端接受）与对不可变 own 形参赋值（前端 L0131 或 L0134）时，内核返回 `Invalid`。语料统计把 `Invalid` 记为不一致，现有语料未出现；现在这两种写法报告范围外。
- `push` 的消费判定补上 `BindOwn` 与 `CallSharedFieldOwn`（通用投影目前不发出它们）。

复审还确认了前端自身的已知问题：`take(p as R); take(p)` 与 `fun f(inout p: R): R = p as R` 前端都接受，按 Guide 10 应分别报 L0131、L0133；双方一致，对照测不出，需在前端单独处理。字段作 Borrow 实参被拒时，内核主区间在根名、前端在字段名，只差偏移，结论一致。修正后语料结果不变（917，0 不一致）。

### 按区间选择函数

语料统计原先按名称选择函数；同一文件中有重载的同名函数时（`produce`、`abs`、`min`、`max`、`drop` 等，多在标准库与夹具中），宿主无法区分，约 60 个函数都报告“函数名有歧义”的范围外。这不是语义缺口，只是统计工具的选择方式。

通用投影新增 `project_range`：按顶层函数在源码中的区间选择，区间内名称位置最靠前的函数声明就是该顶层函数（体内局部函数的名称都在它之后）。语料统计改用它，单文件与带标准源码的单元都适用；按名称选择的 `project` 留给集成测试。[general_overloads](../../scripts/loan_kernel/phase2_replay/tests/general_overloads.rs) 覆盖同一文件中两个重载的 `f`：按名称报告歧义，按区间分别得到 L0131（主区间与前端相同）与接受；去掉区间过滤的变异被测出。

同一主干源码上的结果，两次运行的输出逐字节相同，没有 panic：

| 项 | 泛型函数 | 按区间选择 |
|---|---:|---:|
| 含跟踪槽，与前端对照 | 917（36.9%） | 929（37.3%） |
| 其中双方接受 / 双方拒绝 | 889 / 28 | 901 / 28 |
| 结论不一致 / 主区间不一致 | 0 / 0 | 0 / 0 |
| 无跟踪槽，前端也接受 | 1,249 | 1,285（51.6%） |

### `as` 报告范围外

Inout 与泛型切片的复审曾记录“前端对 `take(p as R); take(p)` 不判移出”。核查后确认这不是前端缺陷：现行 Guide 把 cast 的类型标为延后（Guide 03），完整流水线（`kovenc check`）以 L0165 “cast or type test is unresolved”拒绝整个程序；前端的所有权分析单独调用、不经最终准入时才会把 cast 当作读取而接受，真实程序走不到这条路径。Guide 也没有定义 `as` 的所有权语义，启用 `as` 时需要在新 Guide 中写明（例如 `take(p as R)` 是否移出 `p`）。

测试宿主原先同样把 `as` 当作读取，`fun f(inout p: R): R = p as R` 会被计为双方接受。现在通用投影遇到 `as` / `as?` 报告范围外；`general_borrow_locals` 中借 `(x as R).id` 检查直线白名单的一例移到范围外断言。类型测试 `is` 不变。语料结果不变（929，0 不一致）。

### 受信标准扩展的 `borrow` receiver

Guide 05 只开放受信标准 String 扩展，receiver 只能是 `borrow`；用户扩展在前端类型阶段以 L0164 拒绝。通用投影原先对所有带扩展 receiver 的函数报告范围外（语料 20 个，全在标准库）。现在 receiver 带显式 `borrow`（修饰符保存在声明根的 `Item::Modified` 链上）时，`this` 按 Borrow 形参处理：MoveOnly 时与借用形参共用“不可移出、不可存入、`touches`”等检查，Copyable 时是普通值。`from this` 的借用结果仍报告范围外（ranges.ko 的 6 个）。

| 指标 | 之前 | 之后 |
|---|---:|---:|
| 无跟踪槽（trivial） | 1,285 | 1,299 |
| 可对照（with_slots） | 929 | 929 |
| 结论不一致 / panic | 0 / 0 | 0 / 0 |

14 个 String 扩展都没有移动专属局部，进入投影即与前端同为接受。局限：`this` 解析为 Borrow 形参的分支无法用对照例覆盖，因为能触发它的写法（移出或存入 `this`）只出现在前端已拒绝的用户扩展中；把接受 receiver 的改动撤回的变异由 `general_receiver` 测出。

### postfix `?` 传播出口

`e?` 原先整体报告范围外。现在通用投影先消费 `e`（跟踪槽被移出，对应前端 L0131；借用形参与借用局部报告范围外），再分出 Err 路径：与 `return` 语句相同地取走外层调用已求值的 own 实参、结束借用局部、离开全部作用域后返回；Ok 路径在新块中以解包后的新值继续。`?` 使所在块非直线，借用局部持续到作用域结束，与前端一致（已在直线白名单之外）。仍报告范围外：控制表达式臂内的 `?`、解包出移动专属值（类型未解析）；借用结果函数中的 `?` 也报告范围外，但它通常已在类型阶段被 L0084 挡住（`?` 要求外层返回类型为 `Result`）。

Err 出口只增加一条返回路径，判定只看之后的使用，故拒绝结论不受它影响；`general_propagate` 用清理轨迹（`trace::all_returns`）核对路径形状：撤掉出口、不取走已求值实参、不结束借用局部、把消费改为读取，四项变异均被测出。新上下文复审用 68 个探针函数对照（短路右操作数、循环条件、借用式 `for`、字符串插值、赋值右侧、各种实参模式等），未发现前端拒绝而内核接受的情形；其中短路、循环条件、语句级 `if` 臂与借用式 `for` 的例子已加入回归。

| 指标 | 之前 | 之后 |
|---|---:|---:|
| 可对照（with_slots） | 929 | 933 |
| 双方接受 / 双方拒绝 | 901 / 28 | 905 / 28 |
| 结论不一致 / panic | 0 / 0 | 0 / 0 |

### 借用局部初值调用的非来源 Inout 实参

`borrow val item = view(source, &other)` 原先因初值调用带 Inout 实参整体报告范围外。前端只让借用局部持有 `from` 来源，Inout 实参的独占借用随调用结束（编译器夹具 `mixed_borrow/non_source_inout*.ko` 可运行）。现在宿主放开这一限制：调用本身照常投影为一次带 Inout 实参的同步调用，同一调用内来源与 Inout 实参重叠、Inout 实参不可变或已移出由内核的调用检查拒绝。`general_borrow_inout_args` 的 8 例期望值逐例经前端核对；撤回改动时该测试失败。语料可对照 933→935（新增的两例均为双方接受），0 不一致。

### 同一调用中再次共享触及已保留的根

`observe(view(s), view(s))` 这类写法原先报告范围外：投影在外层调用之前发出后续操作数的嵌套操作，求值顺序被调换。共享操作不改变状态、两个共享借用彼此相容，所以当前面对该根的保留都是 Shared、且后续操作数求值期间对它只作 Shared 实参时，调换不改变判定，现在照常投影。后续操作数移出或 `&` 该根、前面的保留是 Own 或 Inout、或后续操作数内部分块时，仍报告范围外（这些写法若照常投影，前端的 L0131/L0135 会被调换后的顺序掩盖）。`general_shared_reserve` 的期望值逐例经前端核对；不校验后续操作、不要求前面为 Shared、放过 Inout 实参、块检查恒过、先去重再查模式五项变异均被测出。新上下文复审（约 70 个探针函数）未发现前端拒绝而内核接受的情形；它指出“操作数内部分块即范围外”是承重检查却无测试覆盖（去掉后 `obs2(s, if (c) poke(&s) else 2)` 会被静默接受），已补入回归。`general` 中原先断言为范围外的 `two(view(h), view(h)); takeh(h)`（前端接受）移到双方接受。语料可对照 935→941，0 不一致。

### value class 的消费式结构解构

`val (token, n) = p` 中出现移动专属值时原先报告范围外。现在宿主按前端的解构事实（`UnitDestructuringDescriptor`）处理：模式为 Consume 时先消费整个源值（跟踪槽被移出；借用形参 L0133 与部分移出 L0132 报告范围外），再一次性把各分量交给新绑定，移动专属分量各建一个不可变槽（Guide 12）。Copy 模式与 `componentN()` 解构（没有解构事实）沿用原有处理。`general_destructure` 的期望值逐例经前端核对；“读取代替消费”与“分量不初始化”两项变异均被测出。新上下文复审（约 65 个探针函数，覆盖循环、`when`/`if` 臂、嵌套与泛型 value class、资源分量、遮蔽、`return`/`?` 出口）未发现前端拒绝而内核接受的情形；按其建议补入借用局部与 Inout 形参作初值、部分路径消费与循环内重复消费的回归。语料可对照 941→945，0 不一致。

### 根能力（字段级 place K0）

按字段级 place 提案（PR #770，待合并）的 K0，`Local` 增加 `root: Owned | Exclusive | Shared`。Exclusive（Inout 形参槽）须可变，Shared（Borrow 形参槽）须不可变，两者都是入口开放的根槽，否则输入无效；该校验位于所有入口共用的结构校验。入口初始化由宿主在入口块发出 `Init`，内核不另行检查。`check_flow` 拒绝从这两类根移出 MoveOnly 值，覆盖 `Move`、`Transfer`/`BindOwn` 来源、`ReplaceFrom` 来源与 Own 实参，拒绝码为 `MOVE_BORROWED`（前端 L0133），被拒绝的移出视为未发生；清理计划（含 `graph::validate` → `analyze` 的无环链路）、逐条诊断、移动来源与路径事件等其余入口对这两类根报告不支持。被拒绝的 `BindOwn` 与其余交付一致，Own 形参槽按交付成功继续。宿主把 MoveOnly 的 Inout 形参槽标为 Exclusive，并保留原有的移出拦截作为第二道防线；Borrow 形参暂不建槽，留待 K2。内核测试 `root_capability` 覆盖各类移出（含 `BindOwn`）、循环回边上“被拒绝的移出不清空根”、共享与独占使用、能力校验及其余入口；九项变异均被测出。新上下文复审发现无环清理链路绕过根能力检查（会为借用根产出析构动作），已修复并补测试。待 K2 接入 Borrow 形参前确认：借用局部持有期间移出借用根时，内核先报冲突而非 `MOVE_BORROWED`，需与前端对照；宿主的 Exclusive 标记目前没有测试能区分（移出先被宿主拦截）。语料可对照数不变（941），0 不一致。

### 调用实参的一级字段（字段级 place K1）

按字段级 place 提案（PR #770，待合并）的 K1，`Argument` 增加 `field: Option<Field>`。与提案的差异：字段身份内联在实参上，不另设 `Input.fields` 表；结构校验收集全部字段实参，按 `validate_field_table`（允许完全相同的行）保证同一声明在同一所属类型中只有一个身份，效果与字段表相同，并免去改动 `Input` 的全部构造点。字段只出现在 `CallUnit` 的 Shared 与 Inout 实参上：所属类型须是根的类型，形参取字段类型；Own 实参、`ReplaceFrom` 来源、`BorrowOpen` 来源与 `CallSharedFieldOwn` 实参带字段一律无效。`check_call` 的调用内活跃借用按（根, 字段）记录：整根与同根任一字段重叠，同一字段与自身重叠，不同字段不重叠；冲突矩阵与“字段实参仍要求根可用”不变。字段可写性（K2）建模前，Inout 字段实参保守地沿用根的可变性。

宿主把跟踪槽的一级字段（字段在本文件声明）作为 Borrow 或 Inout 实参时按字段投影，独占借用的诊断位于 `&`；Inout 字段实参只在字段为 `var`、根为可变局部时投影，其余报告范围外（“inout field needs field writability”），以免放过前端的 L0134。多级字段、下标与字段 receiver 沿用原有处理。根不可用时 Inout 字段实参的诊断位于 `&`，前端位于字段名，与整根 `&r` 的现有约定相同。Borrow 字段实参的区间从字段名开始，使 L0131（前端标在字段名）对齐；代价是 L0135 中前端标在整个表达式（`inseen(&h.left, h.left)` 前端 @`h`、内核 @`left`），双方都拒绝，主区间差异可见。字段 receiver 与多级字段仍折算为整根共享借用，与同根的字段独占同在一次调用中时（`h.left.peek(&h.right)`）会被误判为冲突，宿主报告范围外。内核测试 `field_arguments` 与宿主 `general_field_arguments` 的期望值逐例经前端核对；内核七项、宿主四项变异均被测出；新上下文复审（69 个探针函数）未发现前端拒绝而内核接受的情形，按其建议补入折算根与字段独占同根的范围外、冲突先前借用取最早者、命名实参与 value class 根的回归。语料可对照数 945→947（以合入消费式解构后的主干为基），0 不一致。

### 字段的可写性（字段级 place K2）

按字段级 place 提案（PR #770，待合并）的 K2，Inout 实参落在一级字段上时的可写性由内核静态判定，对齐前端 `is_mutable_place`（L0134）：`val` 字段不可写；普通 class 的 `var` 字段独占的是 payload，根能力不是 `Shared` 即可写，不要求根可变（`val node` 的 `&node.next`）；内联 value 等其余类型的 `var` 字段要求根可变（`val point` 的 `&point.x` 不可写）；整根仍看 `Local.mutable`。与提案的差异：不另设与 `types` 平行的 `Input.nominal` 表，`Argument.field` 改为 `FieldPlace { field, access }`，可写规则 `FieldAccess::{ReadOnly, Payload, Inline}` 随字段交付。规则由字段声明及其所属 classifier 决定，是声明的事实；结构校验沿用 `validate_field_table` 的附加标志（泛化为任意可排序标志），保证同一声明在一份输入中只有一种规则，并免去改动 `Input` 的全部构造点。`check_call` 中“不可变先于不可用”的次序不变。

宿主从根类型在本文件的主构造器中找到该字段时交付其规则（`var` 且 classifier 为 `class` 为 payload，其余 `var` 为内联），找不到（含 `Box`、`Rc` 等根类型并非字段所属类型、enum 变体载荷）时沿用原有处理；不再以“inout field needs field writability”报告范围外。Borrow 形参（含省略模式）改为跟踪槽、根能力 `Shared`，入口 `Init`：移出由内核报告 `MOVE_BORROWED`（L0133），整根与字段的独占借用报 `LOAN_IMMUTABLE`（L0134），主区间均与前端一致。内建容器的 Inout receiver 落在字段上（`p.xs.add(..)`）时没有 `&`，前端把 L0134 标在 receiver 表达式起点、L0131 标在字段名，宿主按字段在该根上是否可写选择相同的起点（新上下文复审发现，已补回归）；`this` 形式的 Borrow receiver、借用局部与借用式 `for` 绑定仍不跟踪。已知可见差异（双方都拒绝）：根已移出后的 Inout 字段实参，前端先在字段名报 L0131，内核按现有次序先报不可写或在 `&` 报不可用，整根 `val r` 移出后 `&r` 原本即如此。内核测试 `field_writability` 与宿主 `general_field_writability` 的期望值逐例经前端核对（`?` 传播一例经语料工具在带标准库的单元中核对为同一主区间）；内核五项、宿主七项变异均被测出；新上下文复审（约 190 个探针函数）未发现前端拒绝而内核接受或内核更严的情形。语料可对照数 947→1519，0 不一致，两次运行逐字节相同：其中 563 个函数原先只有未跟踪的 Borrow 形参、计为无跟踪槽，现在经内核判定；其余为字段可写性 5、Borrow 形参的移出与初始化 4、未跟踪 place 的独占借用 1 等原先范围外的函数。

### 不可变 handle 上的 Inout receiver（字段级 place K3）

按字段级 place 提案（PR #770，待合并）的 K3，`Argument` 增加 `receiver: bool`，标出普通 class handle 的 Inout receiver。Guide 08 规定这类调用修改的是 payload 而非 handle，因此对齐前端 `is_mutable_receiver_place`（L0134）：带标志时只要求根能力不是 `Shared`，不要求根可变（`val parser` 的 `parser.parseAll()`）；不带标志的整根 Inout 仍看 `Local.mutable`，内联 value 的 receiver（`val point` 的 `point.shift()`）与显式 `&parser` 由此仍不可写，不会放过 Guide 10 禁止的整 handle 替换。与提案的差异同 K2：不设 `nominal` 表，“根类型是普通 class”由宿主判定后随标志交付，内核无从核对类别，只校验形状：标志只能出现在 `CallUnit` 的第一个实参上，形参须为 Inout，实参须为整根；`ReplaceFrom` 与 `BorrowOpen` 的来源带标志一律无效。标志只改可写性，可用性与调用内借用冲突不变，“不可变先于不可用”的次序也不变。

宿主只为用户方法的 receiver（`call.receiver()`）设置标志，条件是模式为 Inout、根是跟踪槽、receiver 表达式的类型为普通 `class`（前端 `expression_nominal_kind`，含跨单元的标准库类型 `StringBuilder`）。取表达式在智能转换后的类型而非局部的声明类型：`val p: Parser?` 经 `p != null` 转换后的 `p.step()` 前端接受，按声明类型判定会使内核更严；内建容器的 Inout receiver 按 Guide 12 要求可变 place，不设标志。不再以“inout receiver on an immutable binding”报告范围外：普通 class 的 `val` 局部与 Own 形参上的 Inout 方法调用由内核接受；Borrow 形参（含省略模式）上的调用与内联 value、泛型参数的不可变根由内核报 `LOAN_IMMUTABLE`，handle 已移出时报 `LOAN_UNAVAILABLE`，receiver 与同根后续实参报 `LOAN_CONFLICT`，主区间均与前端一致。字段 receiver（`h.p.step()`）仍报告范围外。

K3 不实现 Guide 10 的两阶段借用，receiver 在调用开始时立即独占。提案原以为实参读取 receiver 根的调用都会被“operand touches a root reserved by the same call”挡在范围外，实际只有实参是调用（`p.skip(p.peek())`，前端接受）时如此；实参是同根字段（`p.skip(p.pos)`）时宿主按 K1 的字段实参投影，内核报 `LOAN_CONFLICT`，前端报 L0135。这与 `var p` 的现状相同，主区间差异即 K1 已记录的“前端标在整个成员表达式、内核标在字段名”。前端此处的 L0135 与 Guide 10 的两阶段规定不一致，仍作为前端待查问题单独记录。

内核测试 `receiver_writability` 与宿主 `general_receiver_writability` 的期望值逐例经前端核对；内核七项、宿主五项变异均被测出。新上下文复审（109 个新探针函数，连同既有探针集共 502 个，在本提交与基线上逐函数比对）未发现前端拒绝而内核接受；发现一处内核更严：可空 class 的不可变根经智能转换后调用 Inout method（6 例），原因是宿主按局部声明类型判定类别，已改为按 receiver 表达式类型并补回归，修正后这 6 例与前端一致，其余探针结论不变。语料可对照数 1519→1524，0 不一致，两次运行逐字节相同；新增 5 个均为原先报“inout receiver on an immutable binding”的函数，现双方接受。

### Copyable 局部（字段级 place K4）

按字段级 place 提案的 K4，`check_flow` 接纳 `TypeClass::Copyable` 局部；逐条诊断、清理计划等其余入口仍报告不支持。Copyable 局部初始化后始终可用，使用分两种。复制是 Own 实参与 `Move`、`Transfer`、`BindOwn`、`ReplaceFrom` 的来源，属于瞬时读取：不清空槽；在 `check_call` 中只与同一调用中已生效的 Inout 借用冲突，不进入调用内活跃借用表；不是对借用局部根的排他访问；从 Inout、Borrow 形参根复制也不报 `MOVE_BORROWED`。共享借用、独占借用与写入同移动专属值。`Input` 与 `Argument` 不变。

宿主预扫描函数区间，找出出现在独占位置（带 `&` 的实参、用户方法的 Inout receiver）且直接是名称的符号，为其中的 Copyable 局部与形参建跟踪槽：Inout 形参为 Exclusive 根，Borrow（含省略模式）为 Shared 根，Own 形参与局部为 Owned 根。此后它们的用法都走跟踪槽路径。Copyable Inout 形参不登记为“移出 Inout 形参”的拦截对象；Copyable 跟踪槽允许复合赋值，投影为整值写入。不在独占位置出现的 Copyable 值仍不跟踪，以它为来源的借用局部仍报告范围外；字段的复制（`inown(&c.n, c.n)`）仍报告范围外。

新上下文复审在主干上发现三处与 lambda 有关的静默丢失：lambda 体内只涉及 Copyable 值的借用错误被整体跳过（`{ var n = 1; two(&n, &n) }` 前端 L0135、`{ val n = 1; bump(&n) }` 前端 L0134）；共享捕获 `var n` 后在闭包存活期间写入 `n`（前端 L0135）。宿主现在对体内有独占位置或引用外层 `var` Copyable 局部的 lambda 报告范围外。另一例 `{ bump(&n) }` 捕获外层 `var n`（前端 L0135）在 K4 建槽后已按跟踪值的捕获报告范围外。已知可见差异（双方都拒绝，机制在移动专属值上原已存在）：借用局部持有期间对不可变根 `&n`，前端报 L0134，内核先报借用局部冲突；共享成员实参与同一调用中先前的独占借用冲突时，前端标在整个成员表达式、内核标在字段名（同 K1）。

内核测试 `copyable_locals` 与宿主 `general_copyable_locals` 的期望值逐例经前端核对；内核十五项、宿主七项变异均被测出。新上下文复审约 850 个探针函数，其中 724 个在本提交与基线上逐函数比对：结论变化 187 个，162 个由范围外变为与前端一致，3 个为上述错误码差异，1 个由静默接受变为范围外，其余仍在范围外；没有函数从一致变为丢失、更严或错位，也没有 Invalid 或 panic。语料可对照数 1524→1526，0 不一致，两次运行逐字节相同：新进入范围 3 个，1 个因 lambda 体内含独占借用退出。

### 字段与 Copyable 整值写入（字段级 place K5）

按字段级 place 提案的 K5，内核新增 `Op::Write(Argument)`：对 Copyable place（根的一级字段，字段类型 Copyable；或 Copyable 根整值）的一次瞬时独占访问，不改变可用性。判定次序同前端：先可写性（`loan::writable`，字段规则同 Inout 字段实参，整值按根可变性，`LOAN_IMMUTABLE`），再与持有中借用局部冲突（`LOAN_CONFLICT`），最后根须可用（`LOAN_UNAVAILABLE`）。结构校验要求写入落在 Copyable place、字段属于根的类型、不带 receiver 标志、区间位于语句内，字段身份与调用实参的字段共同校验；逐条诊断、移动来源与清理计划入口对含写入的输入报告不支持。

宿主把跟踪槽一级 Copyable 字段的赋值与复合赋值、Copyable 跟踪槽的整值赋值投影为 `Write`（右值先求值；它与 place 同类型，是复制，不发操作）。赋值目标与字段赋值目标的根并入 K4 的独占位置，其中的 Copyable 局部与形参建槽；K4 的 `var` 捕获检查随之冗余并删除，名称目标已全部建槽，未跟踪 `var` 的写入路径一并删除。报告范围外：移动专属字段的写入、多级字段、调用实参求值之中的写入、右值为借用局部的写入，以及根上存在非整根开启（字段链、借用调用、`for` 字段来源）的借用局部时的字段写入——持有表按根记录，否则会误拒写其他字段（`borrow val x = c.k; c.n = 5` 前端接受）。

新上下文复审约 1130 个探针函数，其中 937 个在本提交与基线上逐函数比对：结论变化全部是范围外变为与前端一致，没有静默丢失，没有 Invalid 或 panic。复审发现并已修复：赋值目标建槽后，`for` 的 Copyable 来源（`IntRange`）开启持续整个循环的借用，循环体内写入或 `&` 其根被误拒（`&r` 情形自 K4 起即存在），现按复制读取；可空 Copyable 局部作 `?:`、`!!` 的操作数报告范围外，现只在操作数涉及移动专属跟踪值或借用局部时报告。已知可见差异（双方都拒绝）：右值读取已移出的根（`take(c); c.n = c.n`）时前端标在右值读取，内核按最小区间标在写入目标；循环中写入与移出的组合同既有循环诊断。

内核测试 `field_writes` 与宿主 `general_field_writes` 的期望值逐例经前端核对。内核十二项、宿主十五项变异被测出；`touches_moved` 中被借用 `this` receiver 一支未被测出（只出现在方法体内 `?:` 左侧的子表达式里，宿主测试不投影方法体）。语料可对照数 1526→1551，范围外 90→88，0 不一致，两次运行逐字节相同。

### 借用局部按字段持有

`BorrowOpen` 的来源可以是根的一级字段（字段属于根的类型，并入字段身份校验；仍不带 receiver 标志）。持有表记录（根，字段声明区间或整根，开启区间），排他访问也带字段：Inout 字段实参与字段写入落在字段上，移出、替换、Own 与整根 Inout 实参、关闭存储落在整根上。重叠规则同调用内字段实参：整根与任一字段重叠，同一字段与自身重叠；冲突标注最早的重叠开启。原先按根记录，`borrow val x = h.left` 之后 `visit(&h.right)`、`bump(&h.n)`、`h.n = 3` 被内核误拒。

宿主为借用局部记录来源链的第一级字段（`first_field`：根为名称的成员链取第一级，经 `field_argument` 解析，解析不出时为整根），借用调用取来源实参的链（`pickr(h.left)` 之后 `&h.right` 前端接受），派生借用沿用父借用的字段，`for` 的字段来源同样处理。K5 对“根上有字段借用局部时的字段写入”报告范围外的保守检查随之删除。

新上下文复审 1373 个探针函数（既有探针集 1165 个与新写 208 个），在本提交与基线上逐函数比对：没有静默丢失，没有 Invalid 或 panic；基线上 24 处内核更严全部消除，其余变化都是范围外或主区间差异变为一致。复审发现一处由此暴露的内核更严并已修复：`for` 的 Copyable 来源按根的类型判定，移动专属根的 Copyable 字段（`for (i in c.rg)`）仍开启隐藏借用，循环体内 `c.rg = ...`、`&c.rg` 被误拒；现按来源表达式的类型判定。

内核测试 `field_holds` 与宿主 `general_field_holds` 的期望值逐例经前端核对。内核九项、宿主七项变异被测出。语料结论不变（1551，0 不一致），语料中没有字段借用局部与其他字段访问交错的写法。

### Copyable 字段的复制

Copyable 字段交给 Own 形参是复制，沿用 K4 Copyable 局部的复制语义：瞬时读取，只与同一调用中已生效、与之重叠的 Inout 冲突，不进入活跃借用表，不清空根槽，不做从借用根移出的判定；根不可用时报 `MOVE_UNAVAILABLE`（同 K4，前端 L0131）。结构校验只允许 Own 实参带 Copyable 字段；排他访问不计入字段复制；逐条诊断、移动来源与清理计划入口对含字段复制的输入报告不支持。

宿主把跟踪槽一级 Copyable 字段的值实参投影为带字段的 Own 实参，并且不再把它算作从 inout 形参移出。`inown(&c.n, c.m)`（前端接受）与 `inown(&c.n, c.n)`（前端 L0135 `n`）原先以“operand touches a root reserved by the same call”报告范围外，现由内核判定。从已移出根复制字段的诊断码随之由 `LOAN_UNAVAILABLE` 改为 `MOVE_UNAVAILABLE`（前端同为 L0131）。

新上下文复审 1502 个探针函数，在本提交与基线上逐函数比对：没有静默丢失，没有 Invalid 或 panic，约 57 处结论变化逐条核对。复审发现并已修复：同根的 Inout receiver 之后复制字段（`c.step(c.n)`，前端接受）被内核误拒——前端在实参求值之后才激活 receiver（两阶段），内核把 receiver 当作已生效的 Inout；receiver 的保留与激活建模前，宿主报告范围外。已知覆盖回退：字段复制登记为同根实参后，之后触及该根的复合操作数（`own2(c.n, eat(c))`、`own2(c.n, c.m + 1)`，前端接受）按既有规则报告范围外；这一保守是必要的，嵌套操作先于外层调用发出，放行会把 `eat(c)` 的移出排在复制之前。

内核测试 `field_copies` 与宿主 `general_field_copies` 的期望值逐例经前端核对。内核七项、宿主三项变异被测出。语料结论不变（1551，0 不一致）：语料中报“reserved by the same call”的三个函数是 receiver 保留期间调用 receiver 方法（两个）与操作数内分支（一个），不是字段复制。

### 一级字段的有界穷举

`rust/tests/field_bounded_exhaustive.rs` 在一个移动专属根（两个 Copyable 字段）上枚举至多三条语句的全部直线序列，共 42850 条：借用局部按编号依次开启（整根或字段）与关闭、单实参与双实参调用（Shared、Inout、移出整根、复制字段）、字段写入、移出与整值替换；末尾补齐关闭。每条序列把 `check_flow` 与测试内按规则写成的参照模型对照：是否接受、首个被拒绝的语句必须一致，内核的诊断码须属于参照模型对该语句给出的码集合（只比较码集合，不把内核内部的报告优先级抄进参照模型）。参照规则：整根与任一字段重叠、同一字段与自身重叠；持有中的借用局部与重叠的排他访问冲突；调用内先前的 Inout 与之后任何重叠实参冲突，先前的 Shared 与之后重叠的 Inout 或移出冲突；复制只与先前重叠的 Inout 冲突且不移出根；根须可用，整值替换重新初始化。

对字段持有重叠判定（四项）、排他访问中的字段复制排除、调用内重叠过滤（两项）、复制与 Shared 的冲突臂（三项）、复制条件与写入可用性的十二项内核变异全部被测出；debug 构建约 1 秒。Lean 一侧的字段性质仍待补。

### 两阶段 receiver

按[调用结果提案](offline-kernel-call-results.md) §3 R 落地 Guide 10 的两阶段借用。`CallUnit` 增加 `reserved_receiver`：为真时第一个实参是方法的整根 Inout receiver，在实参求值期间是 Reserved。`check_call` 仍按原规则检查它的可写性（含 K3 不可变 handle）与可用性，并登记为 Reserved：之后的复制（Copyable 字段与 Copyable 局部的 Own 实参）不与之冲突；Shared、Inout 实参与移出照常冲突（这些借用持续到被调返回，激活时重叠），冲突标注不变。结构校验要求标记为真时第一个实参存在、是整根、形参为 Inout；之后的普通 Inout 实参不推迟激活。`check_call` 改为接收 `input` 与被调编号，以免参数过多。

宿主为用户方法与内建操作（`xs.add(xs.size)`）的 Inout receiver 发出标记；索引赋值 `m[k] = v` 不是方法调用，不适用。实参中对 receiver 根的嵌套访问按共享保留处理：只读的嵌套操作（Shared 实参、字段复制）照常投影，移出、独占借用与操作数内分支报告范围外——前端在嵌套处报 L0135，而嵌套操作先于外层调用发出，内核会在 receiver 处报不可用，主区间不同。删除 #796 的“copies a field of a root reserved by an inout receiver”。`p.skip(p.peek())`、`c.step(c.n)`、`h.step(lookh(h) + h.n)`、`xs.add(xs.size)` 等由内核判定；`h.stepb(h.n)`（Borrow 形参）双方都拒绝，主区间差异同 K1。

有界穷举的字母表加入两阶段 receiver 调用（整根 Inout receiver 加一个实参，共八种），参照模型写出 Reserved 规则：复制不与 Reserved 的 receiver 冲突，其余重叠实参照常冲突。序列数由 42850 增到 56404；删除 Reserved 登记、Shared 与 Own/Inout 两个冲突臂对 Reserved 的取舍、复制臂改为与 Reserved 冲突、发出时丢弃标记，五项内核变异均被测出。

与写入、字段复制相同，逐条诊断与清理计划入口对含两阶段 receiver 的输入报告不支持。

内核测试 `two_phase_receiver` 与宿主 `general_two_phase` 的期望值逐例经前端核对；`general_field_copies`、`general_receiver_writability` 中原先报告范围外的 receiver 用例改为内核判定。单元测试测出内核九项、宿主八项变异。语料可对照数 1551 → 1552（`worker.update(worker.read())`），结论与主区间不一致仍为 0；剩余两个“reserved by the same call”是嵌套移出 `worker.update(consume(worker))`（前端 L0135）与 S 类的操作数内分支。

新上下文复审 311 个对抗探针，在本提交与基线上逐函数比对：没有静默丢失，没有 Invalid 或 panic；155 处结论变化中，范围外变为双方接受 99 处、双方拒绝 28 处，内核更严消除 14 处（`v.stv(v)` 一类），主区间改为与前端一致 5 处。复审发现并已修复：设计要求其余入口不接纳两阶段标记，代码未设门控（当时无行为差异，因为这些入口本就拒绝复制），现按字段复制的做法补上。已知既有的内核更严（基线即如此，不由本步引入）：`xs.removeAt(xs.size)`、`xs.removeAt(xs[0])`、`m.remove(m.size)` 前端接受，内核报冲突——内建操作的 Borrow 实参 `xs.size` 被投影为根上的 Shared 借用，前端把它当临时值。保守的范围外：整个 Copyable 局部的嵌套复制（`v.st(takev(v))`）与前面实参中的字段复制之后再读同根（`m.st2(m.k, lookm(m))`），前端均接受。

### carrier 结果的调用点

按[调用结果提案](offline-kernel-call-results.md) §3 C 落地 Guide 12 N1a 的调用点，内核不改。标准库 `take`/`drop`/`dropLast` 交付的 `View<T> from source` 由宿主按合同的唯一来源投影：来源是形参时取对应实参（带 `&` 或需要转换的不承认），是 receiver 时取 receiver 表达式（`xs.take(2)`）。三个位置复用已有机制：

- 显式 `borrow val v = take(xs, 2)`：与借用调用初值相同，在来源根（或一级字段）上 `BorrowOpen`，区间取调用末尾；来源是借用局部或派生 View（`take(v, 1)`、`v.drop(1)`）时继承父借用的根与字段。
- `for (s in take(xs, 2))`、`for (s in xs.take(2))`：先求值调用，再开启覆盖整个循环的隐藏借用，与字段来源的 `for` 相同（`break`、`return` 结束，`continue` 保留）。
- 立即的 Borrow 实参 `read(take(xs, 2))`：沿用借用调用 Borrow 实参路径，允许 carrier 的 receiver 来源与标准库被调方。复审发现该路径按整根保留，`readbi(take(g.xs, 1), &g.n)`（前端接受）被误拒；这在基线的 `lookbi(pick(g.xs), &g.n)` 上已经存在，现与借用局部一致按一级字段保留。

嵌套 carrier（`take(take(xs, 2), 1)`、`xs.take(2).drop(1)`）的来源不是名称或字段链，报告范围外；前端以 L0163/L0164 拒绝的位置（循环内的 carrier 局部、条件初值、成员读取、普通 `val`）宿主不复制准入规则，照旧报告范围外。

carrier 生产者只能来自受信标准源码，回归 `general_carrier_calls` 在带标准源码的单元中分析，期望值逐例与同一单元上的前端核对。宿主变异九项中八项测出；未测出的一项是派生 View 作 `for` 来源时省略对父借用局部的 `BorrowUse`——所在块含 `for`，父借用本就持有到作用域退出，判定等价。语料可对照数 1552 → 1562（C 类 10 个函数全部可判定），结论与主区间不一致仍为 0，两次运行逐字节相同。

新上下文复审 411 个对抗探针，在本提交与基线上逐函数比对：没有静默丢失、Invalid 或 panic；范围外变为双方拒绝 128 处、双方接受 93 处、主区间不同 14 处（循环第二轮的冲突位置、字段链 receiver 或 Borrow 实参来源标在根名称上，基线的非 carrier 写法同样如此）。复审发现的整根保留已修复。前端待查（宿主报告范围外，无丢失）：`readbump(xs.take(1), &xs)` 与 `read(xs.take(bumpn(&xs)))` 前端接受，View 与同根的独占借用在同一调用中并存。

### 其他借用调用

按[调用结果提案](offline-kernel-call-results.md) §3 B 落地，只改宿主。

- Map `requireValue(key): borrow V from this`（Guide 12）没有一般调用事实，由前端的 `map_require_value` 描述符给出 receiver 与 key。作借用局部初值时来源取 receiver，与 carrier 的 receiver 来源相同；它作为内建操作投影（receiver 与 key 都是 Borrow），只在借用局部初值处放行，立即的 Borrow 实参等其余延续（前端 L0164）报告范围外——内建操作不经过一般调用的借用结果检查，缺这道闸门就会被当作普通值静默接受。
- 借用调用的结果交给可空形参：按前端 `borrow_call_argument` 的 `copies`，只有 Copyable 结果交给其可空类型（`Int` → `Int?`）时在实参处复制，借用随即结束，外层调用不保留来源（`two(view(boxed, aux), boxed)`、`twon(view(boxed, aux), &boxed)` 前端接受；对照的非可空 `twoi(view(boxed, aux), boxed)` 报 L0135）。移动专属结果的可空转换（前端 L0164）仍报告范围外。

回归 `general_other_borrow_calls` 期望值逐例经前端核对。宿主六项变异中五项测出；未测出的一项是 `actual != parameter` 条件——形参是 `Nullable(actual)` 时必然成立，已删除。语料可对照数 1562 → 1565（B 类 3 个函数全部可判定），结论与主区间不一致仍为 0，两次运行逐字节相同；剩余两个“borrowed call result outside a proven return”是 U 类（`for` source 中的普通借用调用 `same(source)`、`borrow T from this`），前端报 L0164。

新上下文复审 214 个对抗探针，在本提交与基线上逐函数比对，发现并已修复一处静默丢失：借用调用的来源根是借用局部、其根槽为 Inout 形参时（`borrow val bb = boxed; observe(view(bb, aux))`，`inout boxed`），前端先把借用局部换成规范来源（`canonical_borrow_place`）再以 L0164 拒绝，宿主只检查名称本身而放行。基线上非可空的 `observei(view(bb, aux))` 已有此丢失，可空复制与 `requireValue` 借用局部扩大了触发面；现沿借用局部的根槽判定独占根，修复后同批探针无静默丢失、无内核更严，变异测出。

### 闭包捕获的立即实参与 move 闭包（闭包捕获 L1）

按[闭包捕获提案](offline-kernel-closure-captures.md) §3 L1 落地，只改宿主，不改内核。

- 捕获由宿主按 Guide 07 自行推出（前端的捕获事实只在分析成功时导出）：lambda 体内解析到外层跟踪槽、借用形参或借用局部的名称按符号去重，首次引用按源码区间取；体内直接赋值、且为本函数 Copyable 可变局部的捕获是 mutating。
- 有捕获的普通 lambda 直接作 Borrow 实参时，每个捕获是本次调用的一个操作数：共享捕获为根上的 Shared 实参，mutating 捕获为 Inout 实参，调用返回后不保留；与同一调用其他实参的冲突由 `check_call` 判定（`withe({ look(h) }, h)`、`apply({ v -> x = x + v }, x)` 报 L0135）。
- move lambda 在形成处复制 Copyable 捕获、移出移动专属捕获，闭包值没有 loan；从 Borrow 形参移入由内核以 `MOVE_BORROWED` 判出（前端 L0138），借用局部与 `inout` 形参报告范围外。
- lambda 体不投影到外层的 Input，只检查体内对捕获的使用都落在已证明的位置：移动专属捕获只作一般调用的 Borrow 实参或 Borrow receiver、Copyable 字段读取或作 Borrow 实参的字段的 receiver；Copyable 捕获作方法 receiver 时只接受 Borrow receiver；独占位置只允许 mutating 捕获自身的赋值目标。其余（L0133/L0134/L0135）、嵌套 lambda、`this`、体内自己的移动专属值、闭包局部（L2）与逃逸（L0137）报告范围外。

回归 `general_closure_captures` 期望值逐例经前端核对。宿主十二项变异中十一项测出；未测出的是 move 闭包对 Copyable 捕获的读取——唯一能与之冲突的同一调用先前 Inout 保留已由宿主报告范围外，待 L2 的独占持有落地后可测。语料可对照数 1565 → 1573，双方拒绝 35 → 38，结论与主区间不一致仍为 0，两次运行逐字节相同；lambda 类范围外 18 → 8。新上下文复审 330 个对抗探针，与基线逐函数比对：无静默丢失、无内核更严，范围外变为双方接受 118、双方拒绝 63，主区间不同 2 例（循环内与 `bump(&h)` 的主区间，与不含 lambda 的同构写法在基线上相同）；复审的三个可疑点（内建 Inout receiver、过时注释、首次引用顺序）已收紧。

### 独占借用局部（闭包捕获 L0）

按[闭包捕获提案](offline-kernel-closure-captures.md) §3 L0 落地，为 mutating closure 绑定到局部（L2）做准备，宿主暂不发出。`BorrowOpen` 增加 `exclusive` 标记：独占持有只借本函数局部（`Root::Owned`）的整根，否则输入无效（Guide 07：mutating closure 只写本函数的局部 `var`，`inout` 形参由宿主报告范围外）；要求根可写（同 Inout 实参，`LOAN_IMMUTABLE`，先于不可用）且来源可用（`LOAN_UNAVAILABLE`）；持有期间，与之重叠的排他访问和共享读取（Shared 实参、Copyable 与字段的复制、Copyable 局部的移交与替换来源、共享借用局部的开启）都报 `LOAN_CONFLICT`，主区间是冲突访问，label 是独占开启；开启独占持有与任何重叠持有冲突。冲突的开启照常建立持有，宿主放置的使用与关闭与之匹配。与借用局部相同，只由 `check_flow` 接纳。

内核单元测试 `exclusive_borrow_locals` 覆盖上述规则；一级字段有界穷举的字母表加入独占持有，参照模型按上述规则扩展，三步以内全部直线序列与内核一致。内核十二项变异全部测出（补测 Copyable 移交与替换来源、可写性先于可用性）。新上下文复审没有发现漏报的冲突或共享持有的回归；指出的 `inout` 形参根与诊断优先级两处已按上述规则收紧，文档随之更新。Lean 一侧未同步。

### 闭包局部（闭包捕获 L2）

按[闭包捕获提案](offline-kernel-closure-captures.md) §3 L2 落地，只改宿主，用 L0 的独占持有。

- `val a = { .. }`（有捕获的普通 lambda）在形成处对每个捕获的根开启一个借用局部持有：共享捕获为共享持有，mutating 捕获为独占持有，都以 `a` 的符号登记。`a()` 与把 `a` 作 Borrow 实参是使用；`return`、`break` 与作用域出口沿用借用局部的关闭。
- 关闭点按 Guide 07 的 ASAP drop point：本块中最后一条提到 `a` 的语句之后，不要求直线块；循环内使用时即离开循环之后（Guide 10：离开 loop 的边可析构）。
- 报告范围外：
  - `var` 闭包；
  - `a` 出现在调用 callee 与 Borrow 实参以外的位置，包括复制闭包值、逃逸（前端 L0137）与派生借用。派生借用只能跟住第一个捕获的持有，接受即静默丢失，变异检查确认这道闸门不可省；
  - 共享闭包在循环内使用：前端持有到作用域结束，比 Guide 严（提案 §2，前端待查项）；
  - 关闭按语句放置，比前端按路径、按表达式的 ASAP 粗，二者不同的两种形状：最后一次提到 `a` 的语句也提到捕获的根（`val y = a() + gi(x)`、`if (c) { a() } else { pi(x) }`、循环内 `a(); pi(x); break`，前端接受）；声明之后、该语句之前的语句含 `return` 且提到捕获的根（`if (c) { pi(x); return }; a()`，提前退出的路径上 `a` 已不 live）。其余对根的访问要么在关闭之后，要么在每条路径上都先于 `a` 的使用；
  - 被另一闭包捕获（嵌套闭包持有到作用域结束，Guide 10）与循环内声明。
- L1 中 move 闭包形成时对 Copyable 捕获的读取，现在由独占持有观察到（`val b = move { pi(x) }` 在 mutating `a` 存活期间形成，前端 L0135）。

回归 `general_closure_captures` 期望值逐例经前端核对；原先因“lambda 捕获跟踪值”报告范围外的三个用例改为现行原因或可判定。宿主 458 通过。宿主十八项变异中十七项测出；未测出的一项是 Borrow 绑定的共享捕获分支——它只来自 `for` 元素绑定，而闭包局部在循环内已报告范围外，属不可达分支，已删除。语料可对照数 1573 → 1575，结论与主区间不一致 0，两次运行逐字节相同。

新上下文复审约 327 个探针，没有静默丢失；确认三类内核更严，根因相同：首版只对“同时提到 `a` 与根的 `if`/`when`”报告范围外，同一表达式中 `a` 之后的访问、循环出口路径与提前返回路径上的访问仍被投影成冲突。改为上述两条形状判定后，同批探针与自有 133 个探针均无静默丢失、无内核更严；代价是 `withr(a, h)` 这类同一调用中共享使用的写法（双方接受）也报告范围外。

### lambda 体（闭包捕获 L3a）

按[闭包捕获提案](offline-kernel-closure-captures.md) §3 L3a 落地，只改宿主。

- 不捕获跟踪值的 lambda 体作为独立的 callable 投影成单独的内核输入（Guide 07：lambda 是 callable，`return` 退出最近的 lambda）。lambda 形参按函数类型的形参模式建槽（含隐式 `it`），末尾的表达式语句是结果值；体内的嵌套 lambda 在体的投影中按 L1、L2 处理。取代原先“体内有移动专属值或写入即范围外”。
- 一个函数的结论是外层与各 lambda 体输入的合并：任一范围外则范围外，否则任一拒绝即拒绝，主区间取最靠前者（前端按源码次序报告，实测一致）。`Projection` 不再直接暴露单个输入，调用方只经合并判定取用；只有需要轨迹的测试经 `single()` 取唯一输入，有 lambda 体时报错。
- 对 lambda 外符号的赋值与独占借用、字段等其他形状的赋值目标报告范围外。外层出现在独占位置的名称都会被外层建槽，使 lambda 走捕获的投影，因此外层名称的判定本步不可达，作为防线保留。

回归 `general_lambda_bodies` 期望值逐例经前端核对，原先把 lambda 体内错误写成范围外的三处旧用例改为判定期望（前端 L0135、L0131、L0134，主区间一致）。宿主 465 通过。宿主十一项变异中十项测出，未测出的是上述不可达的外层名称判定。探针 53 个对照，无静默丢失、无内核更严。语料可对照数 1575 → 1578（Y 类 3 个函数全部可判定），结论与主区间不一致 0，两次运行逐字节相同。

新上下文复审（约 420 个探针）确认两处缺陷并已修复：形成处不可达的 lambda（`return`、`break` 之后）被独立判定，内核更严，改为只并入形成处所在块可达的体输入；下标中的 lambda 不进入体的投影，造成静默丢失（基线已有），改为报告范围外。复审另指出语句级的 Nothing 类型调用（基线已有，L3a 后也出现在 lambda 体内）未终止流，内核更严；现与 `return` 相同地离开，表达式内的 Nothing 调用报告范围外。新增变异七项全部测出；修复后语料仍为 1578，复审探针无静默丢失与内核更严。

L3b 复审另指出外层循环中的 lambda 体丢失循环上下文：前端按词法判断循环内的借用局部（L0164）与闭包局部，体的投影原先看不到外层循环，体内 `borrow val` 被静默接受。现在体的投影继承外层循环上下文；两项变异测出，语料不变。

已知的主区间差异（双方拒绝，基线同构写法已有）：前端在一处诊断之后抑制后续诊断，合并判定取最靠前者时可能与之不同，如 `val n = 1; n = runi { ..体内 L0131.. }` 前端只报体内的 L0131，内核取 `n` 上的 LOAN_IMMUTABLE；循环第二轮的错误同理。

### 捕获的 lambda 体（闭包捕获 L3b）

按[闭包捕获提案](offline-kernel-closure-captures.md) §3 L3b 落地，只改宿主。

- 立即实参、闭包局部与 move lambda 的体同样投影成单独的内核输入，捕获在体内按绑定建槽：共享捕获为不可变的 `Root::Shared`（体内移出即前端 L0133），mutating 捕获为可变局部，move 捕获为体拥有的不可变局部。取代 L1、L2 的体内试投影（移动专属捕获只能出现在已证明的只读位置、体内移动专属局部报告范围外）。外层的形成、操作数与闭包 loan 不变。
- 体内对捕获根的独占使用与对 lambda 外符号的写入，除 mutating 捕获自身的直接赋值外，报告范围外（前端 L0134/L0135）；move closure 体内移出移动专属捕获 Guide 未作规定（闭包可被多次调用，前端报 L0133），报告范围外，记为待查项。
- 保留两道实测不可达的防线：体内名称的声明区间判定（外层出现在独占位置的名称总被建槽并成为捕获），以及 Copyable 捕获作内建 Inout receiver（目前没有这样的 Copyable 类型）。

回归 `general_lambda_bodies` 新增捕获用例，期望值逐例经前端核对；原先把体内移出捕获写成范围外的三处旧用例改为判定期望（前端 L0133，主区间一致）。宿主 469 通过。十二项变异中十项测出，未测出的是上述两道不可达的防线。L3a 复审探针、L2 复审探针与自有探针对照，无静默丢失、无内核更严。语料可对照数 1578 → 1580，结论与主区间不一致 0，两次运行逐字节相同；与 lambda 相关的范围外只剩闭包逃逸（L0137）。

新上下文复审（406 个探针）确认两处缺陷并已修复：外层循环中的 lambda 体丢失循环上下文（体内 `borrow val` 静默丢失，L3a 同样存在，已在 L3a 修复）；move 捕获作内建 Inout receiver 时前端接受 `var` 来源，体内按不可变局部建槽导致内核更严，改为报告范围外，前端与 Guide 07“move 捕获是快照”的关系记为待查项。修复后复审探针无静默丢失与内核更严，变异测出，语料仍为 1580。已知的主区间差异：外层形成处已出错时前端不再检查体，合并判定可能取体内更早的拒绝。

### 常量单元与短路执行（剩余分组 1：类型与事实接入）

闭包捕获线完成后，按能力把剩余范围外分为七组（类型与事实接入、调用结果、借用返回证明、可空与控制流、place 与容器写入、部分移出、闭包逃逸），在生产接入前逐组完成。本节是第 1 组的常量部分，只改宿主。

- 含常量声明或读取的单元不发布基础视图（`validate` 拒绝），前端以独立的常量能力 `check_compilation_unit_constant_ownership` 判定。宿主在基础验证失败时改走 `validate_constants`，语料统计的前端侧同样回退到常量能力；投影按单元的常量事实判断所走能力，并与实际通过的验证交叉核对，不一致报告范围外。常量读取每次物化新值（Copyable 内联复制或新的 String 临时值），投影中与字面量相同。
- `&&`/`||` 的右操作数按前端 `short_circuit_plan` 投影为必定执行、不求值或条件执行：常量单元只看左操作数（可带括号）是否为 Boolean 常量读取或字面量；基础单元按 typed 的普通 Boolean 结果与右操作数绕过、必需事实。这同时修正了基础单元中 `false && eat(r)` 一类写法的内核更严（原先一律按条件执行）。

回归 `general_constants` 期望值逐例经前端核对。宿主 473 通过。十二项变异中九项测出；未测出的三项是与前端逐项对齐的冗余判定：基础单元中由 Boolean 结果推出的“不求值/必定执行”已被 typed 的绕过与必需事实覆盖，“必定执行”与条件执行在全部探针上结论相同。语料可对照数 1580 → 1591，无需跟踪的函数 716 → 724，结论与主区间不一致 0，两次运行逐字节相同；原 24 个“Phase 2 事实不全”的函数全部进入投影，其中 4 个转为表达式内的 Nothing 调用（第 4 组）、1 个转为下标触及跟踪值。

新上下文复审（约 340 个探针）未见静默丢失；确认一类内核更严：不求值的右操作数中提到闭包局部时，宿主按语法提及延长闭包持有，前端按实际访问（ASAP）已结束（基础单元原有，常量单元经本节新暴露）。现报告范围外；借用局部按词法提及持有，不求值的提及前端同样计入，照常判定。该闸门变异测出。复审另记：`Type.CONST` 形式的 String 常量作构造实参被当作部分移出报告范围外（覆盖率损失，归第 6 组），`while` 条件读取与循环体移出的主区间差异为原有现象。语料（变基后）可对照 1595，不一致 0。

### 类型待定的局部与无体函数（剩余分组 1：类型与事实接入）

第 1 组的其余部分，只改宿主。

- 类型待最终选择（`Copyability::Unknown`，如待定的 `1 to 2`、未解析的成员调用结果）的局部不建槽：前端只在交付这类值（绑定、实参、捕获）时报内部错误，单元不可对照；单纯绑定与成员读取不检查，函数中其余跟踪值照常判定。结果类型待定的调用（`Call` 或 `to`）触及跟踪值时报告范围外：前端不把其中的实参当作移动，语义待最终类型。
- 只有声明、没有体的函数没有可检查的所有权效果（前端接受）：形参建槽后直接返回。借用返回签名没有体证明来源（前端 L0164），报告范围外。

回归 `general_deferred_types` 期望值逐例经前端核对。宿主 476 通过。四项变异全部测出（含待定调用闸门只限调用形状：放宽到所有表达式会把赋值与安全调用语句误报范围外）。语料可对照 1595 → 1597，无需跟踪的函数 725 → 733，不一致 0，两次运行逐字节相同；“类型未解析”的 11 个函数中 8 个可对照，余 2 个为待定调用触及跟踪值、1 个前端内部错误；“无函数体”的 4 个全部可对照。

新上下文复审（约 340 个探针）确认两处静默丢失并已修复：无体的借用返回签名被当作无效果接受（本节引入）；`to` 的结果在带标准源码时已解析为 `Pair`，前端把操作数移入，宿主却只读取（原有）。现在 `to` 触及跟踪值时不论结果类型一律报告范围外。两项变异测出，语料不变。

### carrier 结果函数体（剩余分组 2：调用结果，W）

只改宿主。`View<T> from source` 与扩展函数的 `from this` 作为借用返回合同的一种：每个返回值必须是 carrier 调用（含范围构造 `rangeView`，其合同来源是第一个形参），来源实参恰为声明的来源形参名称或 `this` 本身，按借用返回读取；其余形状（字段链、括号、派生 View 局部、条件表达式）报告范围外。这与前端生产者证明（`range_producer`）只承认名称与 `this` 一致，宿主更保守之处只损失覆盖率。

只有受信范围源码能声明 carrier 生产者（用户源码报 L0164），测试宿主为此增加了只供测试使用的入口：以测试文本取代 `koven/algorithms/ranges.ko` 并按受信身份分析（`host::standard::replacing_ranges`），用来构造标准库中没有的函数体与前端负例（L0162 来源不符、L0164 条件返回、L0133/L0131 体内移动）。

回归 `general_carrier_results`：标准库 12 个函数逐个投影且内核接受；受信替换中的正负例逐例经前端核对。约 30 个探针未见静默丢失或内核更严。七项变异五项测出：未测出的“范围构造单独证明”是冗余分支，已删除（`rangeView` 本身带 carrier 合同）；“普通借用返回也放行 receiver”是等价变异（返回时仍报告范围外），保留该闸门只为给出准确原因。宿主 481 通过。语料：可对照 1597 → 1603，无需跟踪 733 → 739，不一致 0，两次运行逐字节相同；W 的 12 个函数全部可对照。

新上下文复审（约 180 个探针）确认一处静默丢失并已修复：前端还要求被调方本身是已证明的生产者（`range_call_is_proven`），否则报 L0164；宿主原先只核对来源实参，自递归、互递归和多返回的被调方都被接受。现在镜像前端证明（`producer.rs`）：被调方是范围构造，或其函数体是表达式体或唯一末尾返回、把自己的来源转发给已证明的生产者；成环即否，被调方不在当前文件时不承认。六项变异全部测出，语料不变（标准库 12 个函数都是已证明生产者）。复审另记：receiver 来源（`from this`）不建槽，对 `this` 的违规全靠投影报告范围外，实测未见丢失。

### 带实参的整数运算（剩余分组 2：调用结果，intrinsic）

只改宿主。checked 整数运算（`a.checkedMinus(b)`）的另一操作数是实参，`Char(code)` 的被转换值在前端事实中是 receiver、在语法上是实参；两者都按 Guide 04 作为按值复制的读取投影，与语法实参逐一对应的核对保留。回归 `general_integer_operands` 期望值逐例经前端核对；三项变异全部测出。宿主 482 通过。语料：intrinsic 原因的 4 个函数中 3 个可对照（无需跟踪 739 → 742），`textScalars` 转为下标写入（第 5 组），不一致 0，两次运行逐字节相同。

### 未选定目标的调用（剩余分组 2：调用结果）

只改宿主。不带标准源码的单元里 `x.toString()`、`println(..)` 等没有调用事实，前端照常按求值顺序读取 receiver 与实参。操作数本身不是移动专属值（Copyable 值、类型待定的临时值）时按读取投影，其中的跟踪值在求值中照常判定；移动专属操作数、带 `&` 标记或以函数值槽调用时，交付方式待最终目标，仍报告范围外。回归 `general_unselected_calls` 期望值逐例经前端核对；约 20 个探针未见静默丢失，`while` 条件读取与循环体移出的主区间差异为原有现象。四项变异全部测出。宿主 484 通过。语料：可对照 1603 → 1605，无需跟踪 742 → 744，不一致 0，两次运行逐字节相同；余 4 个是移动专属 receiver 的未选定成员调用（`Box.unbox`、channel `clone`/`send` 等），按设计报告范围外。

新上下文复审（约 170 个探针，覆盖本节与上一节）未见静默丢失或内核更严。复审记录一处原有的主区间差异：不是真实字段的成员读取（String `length`、未解析属性），前端按读取整个 receiver 标在 receiver 上，宿主标在成员名上（`eats(s); val k = s.length`，已解析调用中同样出现）；未选定调用放开后多了一个出口，双方结论相同。另记：前端在 `&r` 的独占借用期间读取 `r.n` 作为未选定调用的 receiver 时不报错，宿主现对带 `&` 的未选定调用报告范围外，日后放开须先核对。

### 同一调用中已保留的根（剩余分组 2：调用结果）

只改宿主。前面的 Shared 实参（含字段与借用调用的来源）和两阶段 Inout receiver（Guide 10）在后续操作数求值期间保持保留，只允许读取。投影在外层调用之前发出嵌套操作，原先只扫描当前块中的嵌套操作，非 Shared 访问或操作数内分块一律报告范围外。现在改为在后续操作数求值期间开启隐藏共享借用（按实参的根或一级字段），在该操作数求值后、外层调用之前关闭；操作数内的跳转随作用域关闭。移出、独占借用由内核在嵌套处判定，与前端 L0135 同处；读取与分支照常投影。Own/Inout 保留之后再触及该根仍报告范围外。

既有测试中原先报告范围外的 18 例改为内核判定，逐例经前端核对，结论与主区间全部一致。回归 `general_same_call_reservations` 及更新后的 `general_two_phase`、`general_shared_reserve`、`general_control_results`、`general`。约 20 个对抗探针（跳转、嵌套、循环、借用局部、字段保留）未见不一致。六项变异全部测出（“整根代替字段”须改内核看到的来源，只改宿主记录是等价变异）。宿主 489 通过。语料：可对照 1605 → 1607，双方拒绝 39 → 40，不一致 0，两次运行逐字节相同；“reserved by the same call”原因清零。

新上下文复审（约 270 个探针，与基线逐例比对）未见静默丢失，确认一类内核更严并已修复：多级成员与字段下的下标（`w.h.left`、`w.rs[0]`）作 Shared 实参时折算成整根，按整根保留会把兄弟字段的独占借用（`&w.g`，前端按路径判定不重叠）误判为冲突。现在经字段折算的保留被后续操作数触及时报告范围外，与外层调用的“folded member and exclusive field”闸门一致；根本身的下标（`l[0]`）借元素即保留整个容器，照常按整根保留。三项变异测出。代价：语料 `pending.ko` 的 `inspect(current.text, if ..)`（可空值收窄后的字段）经折算路径，回到范围外，可对照 1607 → 1606，不一致 0。复审另记：`val w = C(1); w.update(bumpc(&w))` 前端报 L0134（不可变），内核报 LOAN_CONFLICT，同处；`while` 中 break 后再移出的主区间差异为原有现象。

### 借用返回来源错误（剩余分组 3：按决定维持范围外）

剩余的 8 个函数中，6 个是返回借用的来源错误（前端 L0162：返回非来源形参、局部字段或错误分支的转发），2 个是前端 L0164 不支持的形状。宿主全部报告范围外，不存在静默丢失。若让内核判定 L0162，需要新增返回来源操作，并让拒绝不挂在局部上。来源证明已有独立的 `return_origin` 模型，因此用户决定（2026-12-12）这一组维持范围外，不扩展通用投影的内核输入。

### 非空断言与 Elvis 的提取（剩余分组 4：可空与控制流）

只改宿主。Guide 09“共同求值、证明与 owner 原则”和“非空断言 `!!`”规定，从移动专属 nullable owner 取 Value 会消费整个 owner，读取位置（成员 receiver、Borrow 实参、条件、插值）也是如此；Copyable 内值则是复制。原先投影把 `!!` 与 `?:` 当作读取，只要触及移动专属跟踪值就报告范围外。现在的处理：

- `!!` 按消费投影；借用形参产生 `MOVE_BORROWED`（前端 L0133），借用局部和移动专属成员或元素仍报告范围外。
- `?:` 的 null 判别只读取左操作数：非空边整体移出左侧（Copyable 为复制），null 边求值右操作数并按控制表达式的臂尾交出（移动专属值被消费，`return`/`break` 离开该路径），汇合后的移动是“可能已移动”。只投影前端 `elvis_selection` 建立了移出的形状：结果 Copyable，或左侧是移动专属、无闭包存储的具名跟踪局部。其余形状前端两侧都按读取检查（右侧 owner 交给结果后仍可用，与 Guide 不符，属于前端缺口），触及移动专属跟踪值时报告范围外。
- 臂内的 `?` 传播与值位置的 `if`/`when` 一样报告范围外。这是保守边界：直接写在右侧的 `?` 不经此闸门也判定正确；嵌套在臂内的形状前端本身报内部错误（InvalidUnitArgumentType），无法对照，因此这道闸门的变异测不出。
- 起初还为借用调用结果加了闸门。探针显示调用投影已经报告范围外（含嵌套 `if` 臂），这道闸门是冗余的，已删除。

新上下文复审（约 160 个探针）未见静默丢失，确认两类内核更严并已修复：一是左操作数原先在分支之前无条件移出，null 边上左根被误判为已移出（`x ?: idr(x!!)`）；二是前端未建立选择的形状（`mkn() ?: r`、带闭包存储的类型）右侧原先被消费。修复后补充的变异全部测出；左局部的 Copyable 判定与结果 Copyable 的判定重复，已删去。

修复后的聚焦复审（复跑 15 个分歧例，另加 74 个对抗探针，覆盖非空边与 null 边汇合、循环、同调用保留、借用、嵌套 `?:`、泛型与函数字段）未见分歧。

回归：`general_nullable_extraction`；原先报告范围外的 17 例（`general`、`general_field_writes`、`general_short_circuit`）改为内核判定，逐例经前端核对，结论与主区间全部一致。四项变异测出。语料可对照 1606 → 1610，不一致 0。基础单元中安全成员结果（`x?.n ?: 0`）的可复制性未解析，仍报告范围外。

### 值位置的跳转与 Nothing 调用（剩余分组 4：可空与控制流）

只改宿主。Guide 06 规定 `return`、`break`、`continue` 是 `Nothing` 类型的跳转表达式，可以出现在值位置；Nothing 调用同样没有正常后继。原先投影只在 `if`/`when` 的臂中处理跳转，直接写在值位置的跳转（`two(r, return)`、`if (return) ..`）和表达式内的 Nothing 调用（`stop() == 1`、表达式体 `= stop()`、`x ?: error(..)`）都报告范围外。现在两者都交给语句级处理：跳转沿用 `abandon_pending` 取走外层调用已求值的 own 实参（`break` 后循环外再用，前端 L0131）；Nothing 调用照常求值实参后离开。此后的求值落在不可达块中。

新上下文复审（156 个探针）确认一类静默丢失：跳转离开时外层调用节点落入不可达块，原先只把已求值的 own 实参补成移出，已求值的 Borrow、Inout、两阶段 receiver 与保留冲突的检查全部丢失（`eat(r); lk2(r, return)`、`io2(&r, return)` 等，前端拒绝而内核接受；基线中两臂都跳转的 `lk2(r, if (..) return else return)` 早已如此）。现在调用帧记录已求值的全部操作数，跳转时（含 `?` 出口与 Nothing 调用）按由外向内的次序作为部分调用交给内核，再关闭借用、离开作用域。随之调整：
- 本操作数求值期间的隐藏共享借用先于部分调用结束。借用的开闭标记不分路径，跳转之后恢复，使其余路径照常关闭。
- 返回值在外层调用的已求值操作数仍被保留时求值（`lk2(r, return num(r))` 前端 L0135）。
- 下标赋值 `m[k] = v` 的 receiver 在右值之后才检查（`m[1] = return` 前端接受），部分调用不含它；`m.put(k, v)` 则先检查 receiver。

第二轮聚焦复审（新增 99 个探针，与前两个基线逐例比对）又确认三处，均已修复：
- 帧原先由外向内处理，外层的隐藏借用先于内层部分调用结束，内层实参与外层保留的冲突丢失（静默丢失，`lk2(r, numi(r, return))`）。现在由内向外处理。
- 部分调用带着两阶段 receiver 交给内核，内核做了激活检查（内核更严，`q.st3(q.n, return)`）。现在 receiver 单独作为不保留的 Inout 实参检查。
- 下标赋值晚检查的 receiver 原先整个被跳过，可用性检查也随之丢失（静默丢失，`val k = m; m[2] = return`）。现在 receiver 以 Shared 留在部分调用中。

第三轮确认复审（新增 52 个探针）指出，receiver 拆成独立部分调用后，它与同根 Own/Inout 实参的保留冲突丢失（静默丢失，`x.sto(x, return)`）。现在 receiver 单独检查之后，仍以 Shared 保留留在其余实参中：Own/Inout 实参冲突，Shared 实参不冲突（`x.stb(x, return)` 前端接受）。复审者先在临时工作树上验证了这一改法，302 例中除这两例外输出逐字不变。

修复后五项变异测出。复跑复审的全部探针批次后，与前端不一致的只剩几例循环中与两阶段 receiver 的主区间差异，不含跳转的同形写法同样如此（内核在循环中按回边报告后一轮的位置），是原有现象。六项变异测出。回归：`general_value_jumps`，以及 `general_lambda_bodies` 中原先报告范围外的一例（改为内核判定，与前端 L0131 同处）；`general_propagate` 中 Err 出口的实参去向由“移出”改为“交给该调用”。语料可对照 1610 → 1612，不一致 0，“Nothing inside an expression”与“jump inside an expression”两类原因清零。

修复后四项变异测出。复跑复审的全部探针批次后，与前端不一致的只剩几例循环中与两阶段 receiver 的主区间差异，不含跳转的同形写法同样如此（内核在循环中按回边报告后一轮的位置），是原有现象。六项变异测出。回归：`general_value_jumps`，以及 `general_lambda_bodies` 中原先报告范围外的一例（改为内核判定，与前端 L0131 同处）；`general_propagate` 中 Err 出口的实参去向由“移出”改为“交给该调用”。语料可对照 1610 → 1612，不一致 0，“Nothing inside an expression”与“jump inside an expression”两类原因清零。

修复后复跑复审的四批探针，与前端不一致的只剩两例循环中的主区间差异，不含跳转的同形写法同样如此（内核在循环中按回边报告后一轮的位置），是原有现象。六项变异测出。回归：`general_value_jumps`，以及 `general_lambda_bodies` 中原先报告范围外的一例（改为内核判定，与前端 L0131 同处）；`general_propagate` 中 Err 出口的实参去向由“移出”改为“交给该调用”。语料可对照 1610 → 1612，不一致 0，“Nothing inside an expression”与“jump inside an expression”两类原因清零。

### 控制表达式作 `for` 来源（剩余分组 4：可空与控制流）

只改宿主。Guide 12 规定 temporary source 由隐藏 owner 承接，没有别名，只需求值。`if`/`when` 作来源且不触及移动专属跟踪值时（各臂交出调用、字面量或跳转），与调用来源一样处理。

臂中触及移动专属跟踪值的形状仍报告范围外：前端把这类来源当作在回边上重新求值，例如 `if (c) { eatl(l); mkl() } else mkl()` 在臂内报 L0131，`if (c) l else m` 在循环后再用 `l` 时在臂上多报一处。这与“来源只求值一次”的 Guide 不符，属于前端缺口。

回归：`general_control_sources`（带标准源码）。闸门变异测出。语料中“loop source shape”原因清零（两个函数均无跟踪槽）；可对照 1612，不一致 0。

### 臂内的 `?` 传播（剩余分组 4：可空与控制流）

只改宿主。值位置 `if`/`when` 与 Elvis 臂内的 `?` 原先报告范围外：旧的 `abandon_pending` 只取走 own 实参，臂内出口会丢失外层调用其余操作数的检查。跳转改为发出部分调用之后（见“值位置的跳转与 Nothing 调用”），Err 出口与 `return` 一样处理，闸门删除。回归：`general_arm_propagation`（带标准源码，六例逐一经前端核对，结论与主区间一致）；`general_propagate` 中原先报告范围外的一例改为内核判定（前端接受）。语料中“propagation exit”原因清零：`expr_eval` 的 `eval` 推进到同一调用保留折算成员的边界（第 5 组）。至此第 4 组的语料范围外原因全部清零。

这两项的新上下文复审（约 205 个探针，与基线逐例比对）未见静默丢失、内核更严或主区间不同。前端对少数形状本身报内部错误（移动专属 Result 的 `?` 放在控制表达式臂内、`subList`/`withIndex` 作来源），宿主报告范围外。

### 顺序容器元素赋值（剩余分组 5：Place 与容器写入）

`container[i] = value`（含复合赋值）按前端的元素 place 事实投影为一次调用：receiver 为 Inout，index 与右值按值。Map 下标赋值在右值之后才检查 receiver；元素赋值不同，前端在右值之前就检查 receiver 的可写性（`xs[0] = return` 对 Borrow 形参报 L0134），所以 receiver 不晚检查。

以下形状报告范围外：
- `val` 局部的元素赋值。Guide 10 的 mutable place 只含 `var` 与 Inout 根，Guide 12 的元素替换没有规定绑定可变性，而前端接受这种写法。规范未定，不交给内核作更严的判定。
- 下标或右值读取 receiver（如 `xs[0] = xs[1]`）。与 Map 下标赋值相同，落在同一调用保留根的保守闸门内。

新上下文复审（约 218 个探针，与父提交逐例比对）确认三处，均已收紧为范围外：
- value class 字段作 receiver（`h.xs[0] = r`，根不可变）：前端接受，内核按字段可写规则报 LOAN_IMMUTABLE，属于内核更严。
- 普通 class 字段 receiver 的冲突：前端标在整个元素 place 的起点，与字段实参的区间规则不同，属于主区间不同。
- 右值没有正常后继（`for (y in xs) { xs[0] = return }`）：前端在右值之后才检查与存续借用的冲突，因此接受；单次 Inout 立即判冲突，属于内核更严。

现在只投影 receiver 为名称的元素赋值，并对 Nothing 类型的右值报告范围外。第二轮复审（约 340 个探针）指出，下标含 Nothing 子表达式时同理：例如 `xs[boom()] = 1` 与各臂都跳转的 `when`，前端在下标离开后不再检查冲突。现在这类下标在元素赋值和成员实参（`member_root`）中都报告范围外，成员实参的原有缺口也随之修复（`look(xs[boom()])`）。第三轮确认（156 个探针）指出，右值自身类型不是 Nothing、子表达式里却总会离开时同理（`xs[0] = ni(boom(), 0)`）。现在右值闸门也改为 `has_nothing`。这是保守做法：`if (c) return else 1` 这类有正常路径的右值，以及含 lambda 体内 `return` 的下标或右值，也会报告范围外。语料没有覆盖损失。在这两道闸门之下，receiver 的早检查与晚检查判定相同：右值总有正常后继，该路径上会做完整检查。早晚检查的变异因此是等价变异。其余三项变异测出。

回归：`general_element_writes`。语料可对照 1612 → 1615，不一致 0，“writes into an untracked place”清零。

### 顺序容器元素的独占借用（剩余分组 5：Place 与容器写入）

`&xs[i]` 作为 Inout 实参时，投影成容器根的 Inout 借用（Guide 12：`mutate(&container[i])` 对 Array 与 MutableList 合法）。receiver 须是具名跟踪槽（可带括号），诊断位于 `&`。前端对 L0131 标在 receiver，与整根 `&x` 的既有主区间差异相同。

以下形状报告范围外：
- `val` 局部的元素独占借用：前端接受，Guide 10 的 mutable place 只含 `var` 与 Inout 根。
- 同一调用中同根的其他实参（`mut2(&xs[0], &xs[1])`、`mutl(&xs[0], xs[1])`、`wmut(xs, &xs[0])`）：前端按逻辑索引区分元素，根级模型无法表达。
- 字段与嵌套下标作 receiver（`&b.xs[0]`、`&xs[0][0]`）。
- 下标触及跟踪值或含跳转：沿用成员实参的原有闸门。

为控制 `expr.rs` 行数，元素赋值与元素借用的投影移到 `general_input/element.rs`。五项变异测出。回归：`general_element_borrows`。复审（122 个探针）确认的 Nothing 下标问题由上一节的 `has_nothing` 闸门一并覆盖。语料可对照 1615，不一致 0，“exclusive borrow of an untracked place”清零。

### 带括号的 `consume()` receiver（剩余分组 5：Place 与容器写入）

`(m).consume()` 与 `m.consume()` 相同：按 Guide 10，括号透明。闸门改为按去掉括号后的名称判定是否为 owned 本地根，其余照旧，之后的诊断由前端标在内部名称上，主区间一致。变异测出。回归：`general_grouped_consume`。

### `Box.unbox()` 消费拆箱（剩余分组 5：Place 与容器写入）

Guide 11：`box.unbox()` 消费 `Box<T>`，把载荷所有权交给调用方；之后再用原 box 报 L0131。按前端的 `box_unbox_receiver` 事实，投影为 receiver 按值的一次调用，Borrow 形参的拆箱由内核按 L0133 拒绝。变异测出。回归：`general_box_unbox`。语料可对照 1616 → 1617，不一致 0。

### 移入他型局部（剩余分组 5：Place 与容器写入）

`val y: R? = r` 或 `y = r`（目标为可空等他型）：源整体移出，目标以转换后的新值初始化或替换（前端之后对 `r` 报 L0131）。内核的 Transfer 要求同类型，所以投影为源的 Move 加目标的 Init 或 ReplaceFresh。声明与赋值两处的变异都测出。回归：`general_retyped_moves`。`general_callee` 中原先报告范围外的两例（含泛型来源）改由内核判定。语料可对照 1617，不一致 0，“moves into a local of another type”清零。

### Copyable 值的借用局部（剩余分组 5：Place 与容器写入）

借用局部的根是未跟踪的 Copyable 值（如 `val source = 7; borrow val item = view(source)`）时，借用存续期间没有可冲突的访问：任何写入或独占借用都会让根建跟踪槽（K4、K5）。因此借用局部同样按未跟踪的 Copyable 值处理，不再报告范围外。

Copyable 借用局部按值传递（`take(item)`）是复制，与作为 Borrow 实参相同，只是对借用的一次使用。于是写入过、已建槽的根也能判定，例如借用存续期间 `source = 8` 报 L0135。移动专属借用局部按值交出仍报告范围外（前端 L0133）。

三项变异测出。另有一项是等价变异：未跟踪根去掉 Copyable 条件后，有效源码中没有未跟踪的移动专属名称根（object 尚不支持），该条件是防御性的。回归：`general_copyable_borrows`。语料可对照 1617，不一致 0，“borrow local of an untracked value”清零。

新上下文复审（311 个探针）发现两类静默丢失：根是 `const val` 常量（前端 L0162），以及 lambda 捕获这类借用局部（前端 L0164）。修复后根只接受局部与形参，借用局部的符号单独登记，所有 lambda 形态在体投影入口遇到它即报告范围外。复审复核（151 个探针）无分歧，也没有把原来能判定的用例变成范围外。

### 分量移出（剩余分组 6：部分移出）

Guide 08、12 禁止部分移动：v1 不能用字段读取或元素读取从不可复制聚合中移出分量。前端对此先报根不可用（L0131）与借用冲突（L0135），再按分量报 L0132（拥有根的字段）、L0133（Inout 与 Borrow 根的字段）、L0136（元素，不论根）。字段的主区间是最外层成员名，元素是整个下标表达式。

内核新增 `Op::MoveComponent { place, element }`，按同一顺序判定：先判借用冲突，再要求根可用，最后报 MOVE_COMPONENT、MOVE_BORROWED 或 MOVE_ELEMENT。被拒绝的移出视为未发生，不改变可用性。只由 `check_flow` 检查，其余入口报告范围外。

宿主在消费位置（实参、声明、赋值、`!!`、解构源、控制表达式尾值）遇到移动专属的字段或元素时，发出这条语句，并不再求值该表达式。只投影两种链：
- 纯字段链：每级都是字段 projection；
- 纯元素链：下标不读跟踪值、不含 Nothing。

两种链的根都须是跟踪槽。以下仍报告范围外：
- 临时值根；
- 字段与元素混合的链（前端对 `xs[0].r` 没有结构化诊断，对 `l.xs[0]` 报 L0136）；
- 非字段成员（`Box.value`）；
- 下标读跟踪值（前端报在下标内）或含 Nothing（前端接受）。

内核变异 7 项全部测出。宿主变异 12 项中 10 项测出，另 2 项是等价变异：
- Elvis 左侧：现有选择闸门使分量左侧总在范围外；
- 字段 projection 守卫：已知有效源码中，非字段成员的根都不是跟踪槽。

回归：内核 `component_moves`，宿主 `general_component_moves`，以及原先断言范围外的五个用例（改为逐例经前端核对的判定）。

新上下文复审（288 个探针）没有发现静默丢失或内核更严，只有两类主区间差异：
- 循环体首轮已有诊断时，前端不再报回边上的移出，内核仍按流报区间更靠前者。这是基线已有的差异，分量移出可达即拒绝，使它更易触发。
- 根带括号的元素链在根不可用时，前端把 L0131 标在根名上。

两者现都报告范围外。复审另指出的两处已一并补上：元素不得带字段，以及入口报错文案。语料可对照 1617→1619（1 例改为循环内范围外），不一致 0。

第二轮复审用 550 个探针核对修复，没有发现静默丢失或内核更严，只有两类区间不同，都是上一轮修复没补全：
- 括号出现在元素链中间，例如 `(xss[0])[1]`：之前只记住了最内层是否带括号，现在链上任一层带括号就报告范围外。
- `while` 条件里的分量移出：条件每轮都求值，现在也算循环内。

另有两处与本节无关的旧区间差异：
- `for` 的 iterable 里移出跟踪值后，前端会在同一位置报两次；
- 根已不可用时，借用字段 receiver（`h.r.peek()`）的区间：前端标在字段名，内核标在根名。

这两处留待后续核对。

### 闭包逃逸（剩余分组 7）

Guide 07：有捕获的普通 lambda 是 borrowed closure，捕获它的 move closure 同样携带借用。二者可以绑定、移交，也可以作 Borrow 实参同步调用，但不得 return、写入字段或交给 Value 形参，违反时报 L0137。前端按流在交付位置报告，不检查不可达代码；同一位置先报 L0131。立即 lambda 在形成处就报告，先于捕获读取。

内核新增检查点 `Op::Escape(Argument)`：先要求承载值的整个局部可用，再拒绝为 CLOSURE_ESCAPE。它不改变可用性，只由 `check_flow` 检查。

宿主负责识别携带借用的闭包值，并在 Value 实参与返回值（含表达式体）处发出检查点：
- **什么算有捕获**：体内引用了 lambda 之外声明的局部、形参或绑定，或者 `this`。顶层函数、常量与具名 object 不算。
- **闭包局部**：登记后取其跟踪槽，`val h = g` 与捕获它的 move lambda 都随之登记。捕获跟踪值的闭包局部只表现为对捕获根的借用，没有自己的槽。它的逃逸位置（Value 实参与返回值）获准出现：在那里先使用借用，再在根上检查逃逸。持有期间根的移动都与借用冲突，所以根总是可用。
- **立即 lambda**：新建临时槽，在 lambda 处初始化、检查并移出，所以在循环内可以重复形成。逃逸在 lambda 起点必然拒绝，前端也先于捕获读取与体内诊断报告它，所以捕获与体不再投影；捕获跟踪值的立即 lambda 也因此可以判定。
- **名称的区间**：取含括号的整个实参，与前端一致。
- **move lambda**：体内的普通 lambda 借的是它自己的快照，不使它携带借用。

这一节同时修掉了一类原有的静默丢失：捕获未跟踪 Copyable 值（如形参 `n: Int`）的 lambda 逃逸时，前端报 L0137，投影原先接受。

以下仍报告范围外：
- 字段写入与赋值交出借用闭包；
- `var` 闭包局部；
- 能存放函数值的其余表达式（控制表达式、构造、`listOf`）中提到借用闭包；
- 复制或移动捕获跟踪值的闭包局部（沿用原有闸门）。

lambda 体内交出被捕获的借用闭包时，捕获只是共享绑定，内核报 MOVE_BORROWED，与前端先报的 L0133 一致。

内核变异 5 项全部测出。宿主变异 26 项中 22 项测出，另 4 项是等价变异：
- `this` 捕获：投影只接受顶层函数与受信标准扩展；
- 未跟踪的闭包局部：函数类型总建跟踪槽，该分支是防御性的；
- 逃逸前的借用使用：闭包借用在最后一次提及后关闭，逃逸处必然持有；
- 逃逸位置排除 receiver：函数类型没有 `own fun` 方法。

回归：
- 内核 `closure_escape`；
- 宿主 `general_closure_escape`；
- `general_closure_captures` 中原先断言范围外的两例逃逸，改为逐例经前端核对的判定。

语料可对照 1619→1620，原先“closure local used outside a call”的一例可判定，不一致 0。

新上下文复审用约 750 个探针核对，修掉三处：
- **控制表达式初始化的局部**（静默丢失，基线就有）：`val k = if (c) g else h` 之后交出 `k`，前端报 L0137，原先未登记而被接受。现在声明、赋值与交付三处统一检查：值不是 lambda 或名称、类型能存放函数值、又提到携带借用的闭包时，报告范围外。
- **lambda 的结果**（静默丢失，基线就有）：`{ x -> ({ x }) }` 体的结果是逃逸位置，宿主不投影体的结果。现在以函数值为结果、体内含有捕获 lambda 的 lambda 报告范围外。只有一种例外：处在逃逸位置的有捕获普通 lambda，`escape` 在它的起点拒绝，前端也先报外层。复核时发现最初的修复跳过了所有有捕获的外层 lambda，例如 `runfq({ ({ n }) })` 仍被接受，现已收窄为上述例外。
- **括号区间**（本节引入）：Value 实参的逃逸标在含括号的整个实参上，return 标在去括号后的值上。名称与 lambda 现在都按位置取区间。

复审还看到一类内核更严：借用持有期间到达 `return` 后，不可达的 `keepf(g)` 仍被计入。它与既有的“不可达使用延长借用”同类，`runf(g)`、`g()` 写法在基线上就是这样，留作后续。

语料不变：1620，不一致 0。

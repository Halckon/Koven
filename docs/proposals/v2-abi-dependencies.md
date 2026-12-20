# V2 的 ABI、内存模型与语言扩展依赖

> **性质**：非规范候选设计 · **状态**：未启用 · **读取时机**：评审 V2 表示、调用边界与迁移顺序时 · **唯一真源**：本页维护 F01 依赖核对与 F02 最小内部 ABI 草案，语言语义仍见 [Guide v0.98](../guide/README.md)

F01 基线为主干 `c073a06954da56174d26c2ce40f44c3f9e2bc463`。建议先在同一编译单元内验证既有
`KovenNative` 的调用与返回能否保留身份、来源和清理义务。跨版本二进制兼容、C ABI、
动态分派和共享内存各有独立前置条件。本页不批准 ADR、Spec、语言变化或生产接线。

## F01 哪些扩展依赖哪些证明

[演进路线](evolution-13-implementation-roadmap.md) §4–6 提供候选次序。下表只列会改变调用边界的依赖。
[IR0 复核](ir0-ownership-graph-draft.md) 暂只支持离线比对。现有单来源 ABI 的核对可独立进行。

| 议题 | 所需前置与交接证据 | 若证据不足 |
|---|---|---|
| [借用与视图](evolution-02-route-loan-kernel.md) | L0 归一，L1 以 CFG 活性和 `from` 来源集合支持多来源，L2 再处理可空借用，L3 记录逐字段来源，L4 增加独占与重借用。生产切换须另证新旧检查器等价及权限恢复时点。 | 保留当前单来源槽。不能任选一个父 loan 或只靠非空标志恢复权限。 |
| [能力与析构](evolution-04-route-capability-unsafe-suspend.md) | C0 提供具体类型能力，C1 的统一清理规划依赖 IR2 的影子等价证据。每次交付必须能追到移动、复制及正常出口唯一清理责任。 | 相同布局不能代替 `Copyable`、终结行为或跨线程能力。 |
| [动态分派](evolution-03-route-existential.md) | X0-a 依赖 L0、C0，X1 判定接口的动态兼容性，X2 先验证借用打包和来源，X3 再接间接 owner、全程序实现唯一性与精确析构。 | 缺少确定见证或合法来源时拒绝打包，禁止默认分配或把闭包视图强转为接口值。 |
| [裸内存与共享](unsafe-aliasing-contract-outline.md) | U0 先审查来历、别名、失败安全和内存次序，U1 再验证目标布局、分配与释放。C2 的 `RawCell` 影响递归别名判断，C3 `Shareable` 还需能力证明。 | 不从 V1 的 `Rc`、线程入口或指针可传递性推导共享安全。 |
| [外部调用](evolution-07-concurrency-async-io-ffi.md) | FF0 单列不安全边界，FF1 需 U1、AT1 和真实平台签名核对。FF2 才允许 C 导出与回调，FF3 对用户开放还需 U3。借用只保本次调用，回调限无捕获的 C 导出函数及显式上下文，字符串需显式转换，abort 不跨 C 帧展开。 | 内部函数、闭包环境、视图和字符串均不自动取得 C 兼容性。 |
| [跨单元产物](compilation-unit-dependency-rules.md) | J45–J47 还需依赖图、可见性及接口版本校验。按 [ADR-0044](../adr/accepted/0044-project-language-version.md) 区分 `language-version = "1"`、清单格式与未来的 ABI 版本。 | [本地源码模块](../adr/accepted/0046-local-source-modules.md) 合并源码闭包编译，不能据此混链不同版本的目标文件。 |

### 内存模型怎样约束代码生成

- 现有 [Guide 13](../guide/13-program-runtime-standard-library.md) 规定 `join` 返回和对应 `send/receive` 的可见性。
  [线程入口](../adr/accepted/0045-thread-entry-contract.md) 保留具体闭包和单态化启动包，平台线程桥接不改变能力。
- U0 的 MM1–MM7 候选要求检查同址跨线程冲突、至少一写且至少一非原子访问是否有先后次序。
  [事件图原型](../../scripts/loan_kernel/u0_memory_model.py) 可对照 release 发布与读到该值的 acquire 获取。
  单靠 relaxed 或 volatile 不能建立该同步边。给定事件图的可达性检查不覆盖所有弱内存执行。
- [布局与 FFI 原型](../../scripts/loan_kernel/u1_layout_ffi_model.py) 分开检查对齐、填充读取、分配身份与释放配对、
  外部签名和回调形态。还要用目标数据、真实 C 对端和原生故障用例验证，不能从结构大小推出可读字节集。
- AL8 要独立核对地址逃逸、来源、别名和目标对齐。递归含 `RawCell` 的借用不得承诺 `readonly`，
  共享载荷不得承诺 `noalias`，未出现在 `from/flows` 中不能单独证明 `nocapture`。
  [属性原型](../../scripts/loan_kernel/u0_al8_backend_attrs.py) 逐个检查参数类型及所有可达字段类型，
  只跳过已检查的节点。即使已发现 `RawCell`，仍检查其余字段。缺定义、键名不符或类型标记无效时，
  `derive_backend_attrs` 抛出 `InvalidTypeEvidence`，审计返回 `AL8_INVALID_TYPE`，不推导该参数的任何属性。
  传递、来源和逃逸标记必须是布尔值。逃逸参数集合必须是 `frozenset`，名称非空且无首尾空白。
  参数或摘要无效时，审计分别返回 `AL8_INVALID_PARAM` 或 `AL8_INVALID_EFFECTS`。
  [反例](../../scripts/tests/test_u0_al8_backend_attrs.py) 覆盖空表、互递归后缺字段、用字符串 `"false"`
  表示间接传递和用 `None` 表示未逃逸。原型信任字段清单、类型标记与摘要内容，不能发现输入方隐去的字段，
  也不产生目标对齐数值或向 LLVM 发射属性。

## F02 最小内部表示与调用合同

### 先保留 V1 可检查的边界

1. 按 [具体实例计划](../../crates/lang-codegen/src/ssa/unit_plan.rs) 的 `UnitFunctionInstanceKey` 区分目标、
   类型实参、静态接收者、析构身份和 callable 实参。沿用[闭包来源](../architecture/callable-source-abi.md)
   的真实捕获与入口，禁止用同名、相同函数类型或同尺寸环境重新选择实例。
2. 前端发布静态类型、交付和清理事实，typed SSA verifier 核实类型、活性及来源链。
   [FnAbiPlan::koven_native](../../crates/lang-codegen/src/abi.rs) 读取已验证的入口与结果。
   [LLVM 适配器](../../crates/lang-codegen/src/llvm/adapter/call.rs) 的声明和调用共用计划，不补推借用权限。
3. [TargetLayoutPlan::build](../../crates/lang-codegen/src/llvm/layout.rs) 依据目标 `TargetData` 检查大小、
   对齐、溢出及共享控制块。`StringOwner` 与 `RangeView` 都可呈现“指针加两个目标宽度整数”，
   前者负担所有权，后者依赖存活来源。可空值沿用[已准入的表示](../adr/accepted/0033-inline-nullable-representation.md)。
4. 具体闭包携带代码指针与具体环境，`CallableView` 仅有两个指针。
   [受限同步 owner](../../crates/lang-codegen/src/llvm/adapter/scoped_owning_callable.rs) 依次传
   `raw / invoke / dispose` 三个指针。调用与析构见证须匹配载荷类型，不能互换这些表示。

| 边界 | 既有物理映射 | 必须额外保留的证据 |
|---|---|---|
| 入口与实参 | 按入口块形参顺序，`ParamAbi::Value` 传具体值，`LoanAddress` 传地址，`ScopedOwner` 传受限 callable 值。禁止 `Place` 形参。 | 参数数目与角色逐槽匹配。借用模式、所有权移交与实际实体由 SSA 保留，调用者的 backing 覆盖受限同步调用。 |
| 普通返回 | `ResultAbi::Void/Value` 对应 `Return` 的零或单一结果。 | `CallSitePlan::direct` 与 `bind_return` 核对角色，禁止多结果或把借用返回当作普通值。 |
| 借用返回 | `BorrowAddress { source_parameter }` 配 `BorrowReturn`，物理返回实际 loan 地址，允许已验证的派生 loan。 | `CallSitePlan::borrow` 检查零基来源位置对应 loan 形参和指定实参。调用方按[借用延续合同](../adr/accepted/0029-ordinary-borrow-result-continuation.md)维持根保护。 |
| 连续范围 | `RangeCarrier { ty, source_parameter }` 配 `RangeReturn`，内联返回描述符，不附带运行时 loan 字段。 | `CallSitePlan::range` 同样检查来源。按[范围事实](../adr/accepted/0030-range-carrier-source-facts.md)区分新描述符和借用既有描述符，保留必要的父元数据与真实结束点。 |

例如 `arguments = [Loan(a), Loan(b)]`、`source_parameter = 1` 时，指定 `b` 才能通过来源检查。
改成 `a` 即使 LLVM 签名仍为 `(ptr, ptr) → ptr` 也应报 `CallAbiError::BorrowSource`。
[现有回归](../../crates/lang-codegen/src/llvm/adapter/root_exchange_tests/native_abi.rs) 已覆盖此例及范围结果。

### 新表示只在独立证据就绪后加入

- 多来源先在调用点把每个合法形参来源映射到实际 loan，保留可能来源的保护直到相应结束点。
  现有单个 `source_parameter` 无法表达集合，返回地址也无法重建依赖。集合的编码与收窄条件留待裁决。
- X2 候选以载荷地址和只读 `Witness(C, I)` 组成借用值，按接口要求选择方法槽，保留实际接收者权限。
  X3 仅接管已间接持有的普通 class 或 `Box`，内联值需先显式装箱，替换时按旧见证析构释放一次。
  [打包原型](../../scripts/loan_kernel/existential_route_x_model.py) 可核对不逃逸与打包不新增分配。表布局、
  方法入口的具体调用约定与跨单元兼容性待独立决定，不把这一表示用于线程入口或挂起帧。

### 迁移与保真验收

1. 固定源码、依赖、编译器及目标。复用 `lang-codegen-kernel` 的 `abi_boundary_binding`、
   `call_abi_arity`、`target_layout_align` 与上面的回归，逐项对照实例、参数、返回、布局、保护终点及析构次数。
   交换同型来源、调换槽位、提前结束根保护、重复析构时，分别要求相应边界或 verifier 拒绝。
2. 接续 V1 未合并样本。`origin/feature/spec-1043` 在 `3a25cfd14` 的单个不可变 `Int` 快照仅允许一次
   非尾同步转发同一 carrier，终点调用和析构各一次，原调用者返回到续点才退役 backing。
   后续至 `91dd898e3` 已有 `SourceEvidence` 索引，复用其闭包来源、快照与清理证据，另核对实际实参。
   本轮只复用下述 ABI-01 输入，未合入该分支或复核这组受限转发。
3. 后续获批切片应在两个发布宿主分别复核原生值、输出、清理顺序与失败路径，配合优化前后 IR 及目标布局。
   动态分派另比较同一具体接收者的静态调用与见证调用，计数打包分配与析构。差异未解释时保留 V1 路径，
   拒绝未证实的新表示。纯函数和模型测试不能替代原生验证。
4. 新语义与阶段边界须由用户明确启用新 Guide，长期表示与调用决策另立 ADR，具体迁移按批准的 Spec
   先写失败测试。跨单元产物还需独立定义版本不匹配的拒绝与重建策略，现阶段不发布稳定二进制接口。

### F02 首轮直接调用对照

[ABI-01 项目](../../crates/lang-codegen/tests/fixtures/abi01_same_basename_generics/project.toml) 的三份源码和
[预期输出](../../crates/lang-codegen/tests/fixtures/abi01_same_basename_generics/expected.stdout) 取自
`integration@73871a94e` 工作树未提交的 `conformance/refine-extended/pending/abi01_same_basename_generics`。
本树只在清单补了 `language-version = "1"`，避免默认版本警告。macOS arm64 上用 CLI（SHA-256 前缀
`6b8fb1eaeb73`）运行 `kovenc run --project <project.toml> --entry app.main`，退出 0，stdout 与预期逐字节
相同，stderr 为空。临时副本只交换两个 `Int` 调用的目标，仍能运行，前两项包标记却变为
`right`、`left`。仅统计实例数会漏掉这个差异。

[Unit 回归](../../crates/lang-codegen/src/ssa/unit_lower_tests.rs) 用相同源码分别正序、逆序传入
`SourceUnitInput`，每次重新解析名称、检查类型与所有权并验证 SSA。按调用点对应目标源文件、
实参常量、`FnAbiPlan` 的有符号值槽与返回类型，以及 `CallSitePlan` 绑定的实际实体。两个包的
`Dispatch.ko` 各有一个 `Int` 和一个 `Long` 实例。两次均用原始 LLVM IR 编译运行并比对同一份预期输出。
以下命令可在仓库根目录复核类型图和这组直接调用。

```sh
python3 -m unittest scripts.tests.test_u0_al8_backend_attrs
bash scripts/run_codegen_default_tests.sh same_basename_generic_calls_keep_targets_and_value_abi_in_both_unit_orders
```

本轮只覆盖单个 Unit 中的这组标量直接调用。间接调用、资源交付与析构、跨宿主布局和生产属性发射仍需独立验证。

### F02 资源交付与析构

[资源回归](../../crates/lang-codegen/src/ssa/unit_lower_tests/direct_resource_abi.rs)沿用两个 Dispatch.ko 和包别名，分别传递带析构的 Ticket(17) 和 Ticket(23)。按两种输入顺序独立检查交付来源、目标声明、SSA 实参和返回实体。两个直接调用具有相同签名，单独调换目标或调换同型实参仍能通过通用 SSA 校验。同时调换实参与字段值时，两个调用点读到的整数仍和预期相同。回归逐个核对调用点、目标声明、构造表达式的完整区间和实例字段，能识别上述替换及单独互换分配来源的情况。把返回值提前析构再读取时，校验器报告 `ValueUnavailable`。

原始 LLVM 产物在本机两次均输出相同的包标记和实例值，随后依次析构 23、17，各一次。前端保留已移出根的 L0131 及移出来源。此验证只覆盖具体类型的按值直调，不据此启用通用 ABI 或推断其他平台的物理布局。见 [SPEC-1106](../archive/specs/1106-v2-direct-resource-abi.md)。

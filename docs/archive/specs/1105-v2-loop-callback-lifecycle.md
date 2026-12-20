# SPEC-1105：V2 循环内条件交付与同步回调

> **性质**：变更合同与验收账本 · **状态**：done · **读取时机**：核对 CB-02 每轮交付、共享回调和清理顺序时 · **唯一真源**：本片范围和证据

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 2 同轮名称和类型、Phase 3 只读影子与离线资源轨迹 |
| 批准依据 | 用户要求沿 V2 路线复用既有工作树成果，持续推进并本地合流 |
| 前置 Spec | SPEC-1064、SPEC-1079、SPEC-1080 |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

复用 [SPEC-1064](../../archive/specs/1064-v2-prepared-resource-evidence.md) 已预检的 CB-02 原件及预期输出。每轮新建 Ticket，交替按值交付和同步共享回调。沿 [A06 与 B06](../../proposals/v2-kernel-roadmap.md) 区分继续、普通回边和交付后清理，核对实例、目标、访问和清理时序。

## 2. 验收

- [x] 保留原件字节，先实测已知影子结论、正式延后及既有重放边界。核对同轮源码、实际声明与绑定、捕获根和所在分支。对照前独立形成预期，避免用正式动作反推预期。
- [x] 逐轮核对构造、交付或共享访问、回调结束、跳转及析构归属。原件两次调用各执行四轮，改变条件或跳转位置须影响相应的路径。复用已有期望，明确哪些只由离线模型给出。
- [x] 用错误声明、错误根或轮次、遗漏或重复交付、提前归还、清理错序及路径错配验证对照能失败。有界证据不足时保留拒绝。
- [x] 独立复审、定向回归、文档门禁和本地合流。

## 3. 非目标

不变更正式前端、E2/E3、Guide、Refine、SSA 或原生准入。未发布的动态轮次和清理不能记录为正式动作或实际运行结果。不推导一般高阶回调、跨轮别名、任意循环终止或跨线程转交。

## 4. 复现基线

- 复用 integration 工作树的 [CB-02 源码](../../../scripts/loan_kernel/phase2_replay/tests/loop_callback/cb02_conditional_owner_callback.ko)和[预期输出](../../../scripts/loan_kernel/phase2_replay/tests/loop_callback/cb02_conditional_owner_callback.stdout)，两个文件按字节核对，SHA-256 前缀分别是 `300d0684c798`、`71be2aabb85d`。
- V2 `6e8956d8e` 的 dev CLI（SHA-256 前缀 `718ae02f837f`）在开启影子时执行 `check`，5 个函数均一致，命令因所有权事实延后退出 2。用 [Phase 2 宿主](../../../scripts/loan_kernel/phase2_replay/tests/call_graph/mod.rs) 对同一内存源检查，5 个函数的组合判定都接受。普通 B04 对 `invokeTicket` 报间接调用不支持，对 `runTickets` 报表达式不支持。后者含 lambda，不可当作单张输入图。
- 同轮正式检查在条件表达式处给出一项 `ResourceLifetime` 延后和一笔共享捕获，普通析构表为空。原件的预期输出不是运行回执。

## 5. 同轮对照

- [源码核验](../../../scripts/loan_kernel/phase2_replay/tests/loop_callback/source.rs)从同一快照的 main 入口沿两个实参定位所选函数。只接受从零开始、每轮加一且上界不超过四的单层 while，按初始布尔量和实际条件判定交付臂。核对同一计数器传入的构造字段、当前根、所选 own 或 Borrow 形参、间接调用的形参来源，以及观察函数和析构中读取的字段。跳转必须直接位于这层循环的守卫中，比较更新后的计数与入口实参。只解释所选标准打印的无转义文本和单项 Int 字段插值。
- [离线轨迹](../../../scripts/loan_kernel/phase2_replay/tests/loop_callback/replay.rs)用两条实际入口路径驱动内核 Replay。每次构造按入口调用点、根和构造点的执行序号区分。资源图用 BindOwn 转交给选中函数的形参，或用共享调用访问当前根。核对 StorageDead 发生的轮次、持有者、区间及所处的退出边，逐路径用 flow_flags 和 [matches_events](../../../scripts/loan_kernel/rust/tests/support/flow_paths.rs)核对实际执行的清理。verify_bounded_returns 的上限是两次回边，未用它作为四轮路径全集证明。
- 源码侧另按轮次奇偶和实参逐步核销构造、进入与返回、捕获归还、输出、析构和回边。原件两次调用各执行四轮，编号 0、2 共享回调，编号 1、3 按值交付。第一次在编号 0 处继续，第二次在编号 2 处继续。共享轮在跳转前或普通落尾处由调用方析构，交付轮在被调方返回前析构，移空的调用方槽不重复清理。原件 25 行输出逐字节匹配。
- [正式事实](../../../scripts/loan_kernel/phase2_replay/tests/loop_callback/observe.rs)在生成和核销参考轨迹后才读取。五个函数影子与正式检查均接受。构造计划中有一次字段 Copy 和一项 HeapOwner 根义务。另核对一笔 Move、一个共享捕获、回调参数和闭包的来源、所选调用的静态契约及共享借用。仍在交付条件处延后 ResourceLifetime，formed_owned_locals、普通 drops 和借用动作目录为空。描述符中的结束区间没有证明归还动作已发布。轮次、回调结束和逐边析构是离线证据，未执行原生程序。

## 6. 定向验收

- [CB-02 测试](../../../scripts/loan_kernel/phase2_replay/tests/loop_callback.rs)初次走普通 B04 时重现 `B04: unsupported expression`。实现后另将共享访问从资源图删除，纯清理轨迹不变，原对照仍接受。已补查所选共享调用及实参的位置、根和模式，该变异现以 `missing shared access` 拒绝。
- 正例覆盖函数及局部改名、保留同签名的旧名称、对调资源槽、改变观察和析构文本、互换入口实参、交付轮跳转、改变初值或否定条件、把尾部打印移到跳转前，以及零轮和两轮。13 份已通过名称与类型检查的变体仍在本片范围外，包括错构造来源、临时实参、move 捕获、缺失或重复间接调用、不支持的控制更新与错误插值。
- 逐事件替换根、轮次或入口，删除、重复及对调相邻动作，另验错析构方、错回边、整条入口路径缺失、同签名错目标及跨分析复用，均被检出。
- 独立复审发现六个漏检。交付臂多出一次共享访问、反转交付条件边、反转继续条件边、构造登记到 continue 处、交付登记到共享实参处、形参开槽登记到观察函数形参处。修复前六份图均通过资源内核和原对照。另以零轮变体复现了伪造入口区间仍被接受。
- 现在先按同轮源码核对九个块的区间、入口、真假边、两条回边和返回点，再按静态顺序逐条核销构造、形参开槽、BindOwn、共享访问和关闭操作。每个槽都回查根或形参符号，含交付后关闭的空槽。六个变异均被检出。零轮时也逐块检查多余访问、缺操作和错误区间，截断图、错误调用表、越界槽或错配符号均拒绝，调换两个槽并同步更新引用仍通过。
- 在 `scripts/loan_kernel/phase2_replay` 下使用独立目标目录和 `CARGO_PROFILE_TEST_DEBUG=0`，运行 `cargo test --offline --locked -j1 --test loop_callback`，复审修复后 9 项通过，零过滤。相同目标的 `cargo clippy --offline --locked -j1 --test loop_callback -- -D warnings` 与四份 Rust 文件的 `rustfmt --edition 2024 --config skip_children=true --check` 通过。
- 本地合流提交 `c2ede20ac`。独立复评重跑 9 项并另验两项探针。原件的两次调用各有两轮共享和两轮交付，每轮分别核销 12 和 6 个事件，共 72 个。合流树同时选取 `loop_callback`、`resource_trace`、`b04` 至 `b06` 等相关目标，原件与变异通过定向复验。正式前端仍延后，未获得原生执行或跨宿主证据。

## 7. 合流语料

在 `bb85d77df` 用本机 dev CLI（SHA-256 前缀 `8e8482782b65`）运行 [影子门禁](../../../scripts/check_ownership_shadow.py)。829 个文件中 2,368 个函数，2,366 个一致、2 个范围外，零分歧。118 个文件未比较、21 个无报告。另有 4 份虽有报告但退出 2，其中包括本片的 CB-02。相较 SPEC-1098 新增的 5 个函数均来自该原件。随机差分种子 110407 生成 80 份，76 份参与目标函数对照，4 份未比较，零失败。固定语料外的探针单独报告。

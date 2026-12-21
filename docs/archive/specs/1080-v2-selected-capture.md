# SPEC-1080：V2 选择闭包的捕获来源与借用结束

> **性质**：变更合同与验收账本 · **状态**：done · **读取时机**：核对闭包二选一后的借用、调用与逃逸时 · **唯一真源**：本批范围及验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 3 只读所有权影子及离线重放 |
| 批准依据 | 用户要求沿 V2 路线继续开发并本地合流 |
| 前置 Spec | SPEC-1049 |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

接续 [V2 路线](../../proposals/v2-kernel-roadmap.md) 的 A03。对两个具名的共享捕获闭包，沿布尔条件的两条路径分别确定被选中的捕获来源，检查同步借用、重复调用和返回逃逸。投影只读同一单元的语法、名称和类型。正式所有权结果只用于后续对照。

## 2. 验收

- [x] 用 [CB-01 两份原件](../../../scripts/loan_kernel/phase2_replay/tests/selected_capture.rs)复现影子退出。要求正例进入内核并接受，负例由内核给出 L0137 对应拒绝，核对完整的使用与形成区间。
- [x] 分别核对未选环境的分支入口清理、所选实参的借用和归还，以及所选捕获在影子路径上的最后使用与结束。覆盖零次、一次和重复调用，区分正式发布动作和离线推导。
- [x] 调换来源、臂或调用顺序，提前或遗漏结束都须能被发现。补充改名、换序或其他正反变体。缺少同轮来源、借用权限或消费路径证明时保留范围外。
- [x] 两份原件实际对照一致后收紧影子门禁，定向回归、独立复核并在合流树核对固定语料。

## 3. 非目标

不改变 Guide、正式判定、E2/E3、SSA 或原生执行。不推断任意闭包别名、循环中的动态环境、跨线程调用或复杂捕获的清理。未发布的选中环境结束点只作为影子判定证据。

## 4. 捕获、转交和诊断

- [SPEC-1049](../../archive/specs/1049-v2-shadow-origins.md) 的两份 CB-01 原件保持原字节。重复调用和逃逸的 SHA-256 前缀分别为 `8af483bcab56`、`3e57d9909ce0`。`d3b864f28` 的重放断言两者因闭包局部在调用外使用而退出。合流树的 `probe` 进入内核并接受，`escape` 拒绝为 `CLOSURE_ESCAPE`，与正式 L0137 的使用区间 `337..345` 和形成区间 `265..276` 一致。
- [选择投影](../../../crates/lang-frontend/src/ownership_checking/kernel_projection/selection.rs)只接纳两个具名、各有一个可证共享捕获的无参 Unit 闭包。按符号追踪唯一交付处，核对声明与签名的源身份。[回调投影](../../../crates/lang-frontend/src/ownership_checking/kernel_projection/selection/callback.rs)核对同文件选定目标、借用模式、实参映射与调用点。直接调用或按同一个整数形参递增阈值守卫的调用可以重放。
- 正式观察表在分支入口发布未选环境的捕获结束和析构，在正常返回点发布实参借用结束与选择结果析构。所选环境的捕获结束由影子逐路径推导。被拒绝的返回没有正式清理表。交换臂或声明后按同源 lambda 身份核对形成标签。先前移出、闭包体非法移出和消费前冲突分别以正式第一条诊断核对 L0131、L0133、L0135。
- 复审发现选择前提前返回或中止时，继续持有两份捕获会误报 L0135。分支退出时触及捕获根、回调含中止路径、存在第三个活跃闭包或缺少消费证明时退出对照。假臂捕获之后又有同根持有时，合流中的冲突来源顺序可能与字节次序相反。选择到消费之间对该根的非共享访问暂不比较，只读访问仍比较。其他普通借用按各自路径保留。

## 5. 定向验收

- `cargo test -p lang-frontend --lib ownership_checking::kernel_projection::` 通过 15 项。[路径测试](../../../crates/lang-frontend/src/ownership_checking/kernel_projection/selection/tests.rs)覆盖原件与换臂、两个分支、零至两次调用共 12 条轨迹。调换捕获根、分支或调用点，删去未选捕获结束、实参归还、所选捕获结束或环境释放，调换和提前结束均能检出。
- `phase2_replay` 通过 46 项，包括 `selected_capture` 10 项、`general_closure_captures` 和 `general_closure_escape` 共 25 项，以及 `general_shared_reserve`、`general_folded_reserve` 和 `general_two_phase` 共 11 项。使用合流后的字段路径输入，所有捕获与所选闭包实参都按整根借用核验。
- [影子门禁](../../../scripts/check_ownership_shadow.py)移除两条旧例外，最低一致数从 2,359 提高到 2,361。`python3 -B -m unittest scripts.tests.test_check_ownership_shadow` 通过 18 项。
- 独立复审后新增 3 个红测。同一份源码和索引重新解析名称时，声明区间相同仍能混入旧签名。选择前先移出捕获根再进入无出口循环时，影子误报冲突。回调体永不返回时，原图仍推导正常归还。现在复用[签名来源身份](../../../crates/lang-frontend/src/type_checking/compilation_unit/model/provenance.rs)和同轮的 `loop_falls_through`，有可达 `break` 的对照仍准确保留 L0135。复跑选择、捕获及逃逸共 36 项通过。
- [CLI 开关回归](../../../crates/lang-cli/tests/ownership_shadow_cli/captures.rs)先用旧版 `86d232a854a6` 复现 `probe` 范围外，合流版本另核对 4 个和 3 个函数的一致报告，开关前后的正式输出和退出码须相同。
- 再次复核将移出和提前退出拆成两条语句，原先仅检查同一语句的保护仍会误报。选择处现复用入口可达性，已不能到达的选择不再当作后续使用依据。覆盖无出口循环、无条件返回、终止调用、两臂均退出以及仍能正常到达的两项反例。选择重放增加到 12 项。签名来源回归 5 项、前端投影 15 项、CLI 捕获 5 项通过，后者包括既有本机执行对照。

独立复评确认同轮来源和跨语句退出保护已生效。两份 CB-01 原件在正式 CLI 上合计 7 个函数均进入一致对照。影子开关套件 26 项通过。旧回归把共享捕获可复制变量的 `bump(&n)` 当作范围外，复核 SPEC-1073 与本批的正式首错均为 L0135，现核对内核 `IMMUTABLE_CAPTURE` 与 `&` 位置，保留闭包外可写和嵌套独占范围外对照。共享核验见 [SPEC-1089](1089-v2-assignment-evaluation.md)。

# SPEC-1049：V2 借用返回与闭包捕获的影子覆盖

> **性质**：变更合同与验收账本 · **状态**：done · **读取时机**：核对借用逃逸或捕获来源的影子证据时 · **唯一真源**：本批范围及验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 3 只读影子及独立验证 |
| 批准依据 | 用户要求按 V2 路线继续开发、接续工作树并本地合流 |
| 前置 Spec | SPEC-1083、SPEC-1046 |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

按[实施路线](../../proposals/v2-kernel-roadmap.md)核对仅凭同轮名称与类型可证明的借用返回来源。复用原有集成树的闭包样例，分别验证捕获、拒绝和执行。保持前端为唯一正式判定者。

## 2. 验收

- [x] A02 针对 `z23_neg_borrow_escape.ko` 的局部根语义拒绝验证完整返回区间、声明来源和错误先后。须证明该值来自函数内独立持有的局部槽，不凭局部名称判断来源。无法证明的借用别名和未跟踪槽继续保守处理。
- [x] 复验第一组返回表达式中实测的五处分歧及复审新增的反例。穷尽条件与短路不得引入不可达出口，已移出实参的可用性错误保留名称区间。循环中的错误不得掩盖本轮有效的拒绝。确认正式诊断、退出码和输出不变。
- [x] A03、A04 复用集成树同一组捕获或转交输入。核对可比较的接受与拒绝、区间和根，区分前端拒绝、影子范围外和原生未支持。只在可达原生路径核对输出与释放。
- [x] 独立复核反例、定向回归并刷新合流树影子门禁。

## 3. 非目标

不改变 Guide、所有权诊断、生产降低或 ABI。不以语料总数替代逐例验证，不将未比较的路径计作一致。

## 4. 输入身份与证据边界

- 以 `a08b19e61` 为合流起点。与 `integration` 树 `73871a94e` 的 `conformance/refine-extended/pending` 逐字节核对。四份 CB-03 已跟踪原件和未跟踪的复用拒绝例（SHA-256 前缀 `fbfaa491caff`）见 [CLI 输入](../../../crates/lang-cli/tests/fixtures/ownership-shadow)。两份未跟踪的 CB-01 选择与逃逸输入分别为 `8af483bcab56`、`3e57d9909ce0`。七份原件均进入影子语料。
- 用开发版 `929e6708ffcd` 预检。CB-03 持有式实参的具名、无捕获、资源及标量原件均能静态检查，原生构建均报 `UnsupportedNode`。CB-01 正例也在原生构建停下。CB-02 条件持有者样例（`300d0684c798`）的五个函数影子一致，`check` 因所有权事实延后退出 2。该样例只预检，未引入仓库。
- [CLI 对照](../../../crates/lang-cli/tests/ownership_shadow_cli/captures.rs)固定资源再次使用的 L0131 与先前移动标签。持有不同根时允许捕获，改为持有被捕获根时核对 L0135。另以离线投影直接断言捕获位置和持有冲突来源。局部 move 和共享回调执行对照分别核对标量输出及资源析构恰好一次。
- [选择闭包](../../../scripts/loan_kernel/phase2_replay/tests/selected_capture.rs)逐臂比对捕获根、使用位置和未选环境的释放。两个条件初始化器均指向同一形参，并有进入和可派发记录。同一实参在观察表中依次开始借用、结束、析构。调换两臂或伪造根会被拒绝。逃逸原件唯一的 L0137 主区间为 `337..345`，形成位置为 `265..276`。两个原件中的选择函数都在影子范围外，未证明动态执行次数、合流后被选的环境或其捕获结束点。

## 5. 复审与对照

- [局部来源](../../../crates/lang-frontend/tests/ownership_borrow_origins.rs)按同轮声明身份、槽、构造及类型检查。局部直接转发仅处理无需转换且可证明的形式。复审给出的下标与临时 `size` 辅助实参无法证明为稳定字段链，局部来源退出对照，原形参转发继续比较。穷尽后未访问的 `else` 不再触发局部来源拒绝。
- [控制流](../../../scripts/loan_kernel/phase2_replay/tests/general_control_reachability.rs)在同一单元核对选择器、短路、跳转和首轮诊断。不可达闭包引用不延长持有。嵌套 `when` 的定型可达性与普通控制流保留的出口可能不同。若后者仍读取已关闭的闭包，明确退出对照。另测相同选择器上的普通局部，防止误删正式检查仍能触及的出口。
- 与 V1 的预合流只在临时前端副本完成。对接办法见[合流与 V1 对接](../../proposals/v2-kernel-roadmap.md#合流与-v1-对接)。样例哈希、日志和预演补丁不作为第二份输入提交。
- [循环次序](../../../crates/lang-frontend-kernel/src/ownership/loop_order.rs)区分条件或循环体已经报告错误的循环与仍需检查的内层循环。前者保留首轮、显式退出及可达的正常尾部，不把移出再次送入条件中的提前返回。内层仍可使用原不动点中实际发生的移出。复审发现赋值两端都可能为空时，具体路径恢复也须遵循同一出口规则。普通查询和既有移出来源查询仍遍历全部后继。

## 6. 本机定向验收

macOS arm64，开发版 CLI 的 SHA-256 前缀为 `09599b53b1d2`。直接调用 `kovenc check`，在同一路径对比原开发版 `929e6708ffcd` 和本轮构建。去除影子报告后比较退出码、标准输出和诊断全文。

| 输入或命令 | 结果 |
|---|---|
| 80 个临时变体，含局部、具名转发、括号、控制流及捕获 | 原 19 一致、42 范围外、19 分歧。现 67 一致、13 范围外。原分歧中 17 个一致，2 个嵌套条件不具备捕获存续证明。原已比较一致的输入均保持一致 |
| 补测循环条件重建根与双槽赋值恢复 2 例 | 原 1 一致、1 区间分歧，现均一致。与前组共 82 例正式结果不变 |
| 前端 `ownership_borrow_origins`、内核 `return_origin::` 与 `ownership::loop_order::`、CLI `ownership_shadow_cli` | 分别通过 12、20、7、25 项，库测试仅运行指定过滤组 |
| 离线 `phase2_replay` 和 `rust` 宿主 | 前者按来源、控制流、捕获和同调用预留选取 18 个测试目标，123 项通过，严格 Clippy 和宿主全目标编译通过。后者 `--test replay` 49 项通过 |
| `python3 -B -m unittest scripts.tests.test_check_ownership_shadow` | 17 项通过。覆盖基准、已知例外和带报告的退出 2 单列 |

### 合流门禁

- `scripts/check_ownership_shadow.py --jobs 3` 复验 827 个文件。2,360 个函数中 2,354 个一致、6 个范围外、0 个前端未支持。另有 118 个未比较、21 个无报告，分歧和门禁错误均为 0。
- 3 个文件有报告但 `kovenc check` 退出 2。分别为 [wrong_root](../../../crates/lang-frontend/src/ownership_checking/compilation_unit/dataflow/drop_planner/owner_transport/tests/lp01_retained_callback/wrong_root.ko)、[cleanup-conditional-after-join](../../../scripts/loan_kernel/differential_cases/cleanup-conditional-after-join.ko) 和 [flow-loop-restored](../../../scripts/loan_kernel/differential_cases/flow-loop-restored.ko)。报告一致只说明已比较的判定一致，这三次检查均未成功退出。
- `scripts/ownership_shadow_fuzz.py --seed 104900 --count 64` 中 58 个目标函数可比较、6 个未比较，含辅助函数共 754 次一致，失败 0。
- 前端影子单元测试 13 项通过。`cargo fmt --all -- --check`、前端、内核与 CLI 相关库及定向测试的严格 Clippy、`cargo check --workspace --all-targets` 均通过。未运行全量测试、跨宿主发布验收或持有式实参的成功原生对照。

# SPEC-0976：所有权影子随机差分与带 `&` 实参的名称区间

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：维护影子随机差分，或内核调用实参的诊断区间时 · **唯一真源**：本切片的范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 2（所有权检查）；改内核输入、投影与脚本，不改前端判定 |
| 语言规范 | 不改变 Guide |
| 批准依据 | 2026-12-14 用户同意门禁之后依次收敛范围外与已知内核更严、区间差异 |
| 前置 Spec | [SPEC-0977](0977-ownership-shadow-ci-gate.md)、[SPEC-0975](0975-ownership-shadow-scope-batch1.md) |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

仓库语料与标准库上的范围外已接近饱和（全仓 14 个，其中 10 个为前端拒绝的负例；标准库 112 个函数中 110 个被通用投影覆盖），真实代码没有触到的分歧看不到。本切片用按种子生成的程序扩大对照面，并修正由此发现的第一类分歧。

## 2. 范围

1. `scripts/ownership_shadow_fuzz.py`：按种子确定性地组合移动、共享与独占借用、字段与元素、借用局部、闭包捕获、分支与循环，生成一个被测函数；在影子开关下运行 `kovenc check`。分歧、崩溃、约定外退出码、报告格式错误，或被测函数 `f` 一个都没进入对照时失败（前置声明的函数总能对照，不计入），失败源码复制到 `--keep`；范围外按原因计数。报告解析与崩溃判定复用 `check_ownership_shadow.py`（`Report.scoped` 新增范围外原因）。不进 CI：用于开发时扩大差分。
2. 内核 `input::Argument` 新增 `name: Option<Span>`：带 `&` 标记的实参在标记之后的 place 名称区间（字段实参为字段名，元素实参为括号内的根名）。`ownership::loan::check_call`：
   - 不可用（`MOVE_UNAVAILABLE`、`LOAN_UNAVAILABLE`）报在 `name`，不可变与冲突仍报在 `span`（`&` 起）；
   - 根确定已移出（`Empty`）时，带 `&` 的实参先判可用、再判可写，与前端一致。
3. 投影在三处带 `&` 的实参（整根、一级字段、元素）上填入 `name`。

## 3. 发现与处理

随机差分 2000 个程序（种子 0–1999）在基线 `87145f286` 上有 8 个区间不同，前端与内核都拒绝：

| 类别 | 数量 | 处理 |
|---|---|---|
| 已移出的根作为 `&x` 实参：前端在名称处报 L0131，内核报在 `&`（最简 `eat(a); bump(&a)`；离线测试中原记为已知主区间差异） | 4 | **本切片修复**；同时修正原记为差异的 4 个离线用例（字段名、元素根名、同一调用中前一实参移出后的 `&h.right`、移出后不可写字段） |
| 循环内：前端先报首轮诊断、不再报回边，回边上的移出报在移出处（“may be used again on the next loop iteration”）；内核按合流后的状态取区间最前的拒绝 | 4 | 后续：需要内核表达前端的循环报告次序；与既有范围外原因 “moves a component inside a loop” 同源 |

已知仍不同（随循环类一并处理）：分支合流后的可能移出作为 `&x`（`if (c) { take(r) }; poke(&r)`，`val r`），前端报 L0131 在名称处，内核报不可变在 `&`。内核的合流状态区分不了分支合流与循环回边；按“只在确定移出时先判可用”处理，相对基线不新增分歧。同类还有 `when` 中只有一个分支移出，以及合流后可能移出的根上的不可写字段 `&h.fixed`（复审 m6、z1）。

## 4. 非目标

- 不把随机差分加入 CI；不改变影子报告格式与门禁失败条件。
- 不处理循环报告次序（第 3 节第二类）。

## 5. 验收

- [x] 先写失败测试：`general_borrow_inout_args::a_moved_root_passed_inout_is_reported_at_its_name`、`general_inout::a_moved_root_passed_inout_is_reported_at_its_name_before_writability`，并把四个原记为差异的离线用例改为前端位置；修复前均失败。
- [x] 期望位置逐例用 `kovenc check` 的前端诊断核对。
- [x] 随机差分 2000 个程序：区间不同 8 → 4，剩余 4 个均为循环类，无新增。
- [x] 全仓门禁零分歧。

## 6. 验证记录

| 验收项 / 命令 | 结果 | 说明 |
|---|---|---|
| `cargo test`（`scripts/loan_kernel/phase2_replay`） | 537 passed | — |
| `cargo test -p lang-frontend-kernel` | 224 passed | 含有界穷举测试 |
| `cargo test`（`scripts/loan_kernel/rust`） | 124 passed | — |
| `python3 -m unittest scripts.tests.test_ownership_shadow_fuzz scripts.tests.test_check_ownership_shadow` | 15 passed | — |
| 变异：忽略 `name`；任何不可用都先判可用；不先判可用 | 6、1、3 项失败，均被捕获 | 第二项即循环首轮回归，由 `general_inout` 的循环用例捕获 |
| 第一次实现（实参求值处的可用性检查点 `Op::Probe`） | 放弃 | 看不到同一调用中前一实参的移出，且错误恢复会掩盖前一实参正确的拒绝（`visit(h.left, &h.right)` 由 72 变 81）；改为实参携带名称区间 |
| 实现中的一次回归 | 已修正 | 起初按“根是否可用”而不是“哪种拒绝”选区间，使不可变拒绝落到名称处（随机差分 s1328） |
| 新上下文复审 | 1 项中、1 项低、1 项信息，均已处理 | 只用构建好的 kovenc 跑约 60 个 shadow 探针与 300 个种子的随机差分：① 括号元素根 `&(xs)[0]` 的名称区间取了整个表达式（起点在 `(`），改为括号内的根名并补测试（先失败）；② 随机差分的“未对照”保护把前置函数计入、几乎不会触发，改为只看被测函数 `f`（`compared_f`），并补约定外退出码、对照前操作错误、`f` 全部范围外三条路径的测试；③ 第 3 节补记 `when` 单分支移出与不可写字段两个同类已知差异。其余整根、字段、两阶段 receiver、立即执行 lambda、借用局部、同一调用前一实参移出等站点一致 |

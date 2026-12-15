# SPEC-0978：所有权影子在循环中的报告次序

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：维护内核循环中的拒绝位置，或影子对照的区间差异时 · **唯一真源**：本切片的范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 2（所有权检查）；只改内核的拒绝位置与投影入口，不改任何判定 |
| 语言规范 | 不改变 Guide |
| 批准依据 | 2026-12-14 用户同意门禁之后依次收敛范围外与已知内核更严、区间差异 |
| 前置 Spec | [SPEC-0976](0976-ownership-shadow-fuzz-and-argument-names.md)（随机差分发现的循环类） |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

前端只用循环前的状态检查一次循环体；循环体没有错误时，循环体中移出、在循环头仍活跃的值报在移出处（“moved value may be used again on the next loop iteration”）。内核按不动点合流，判定相同，但按区间取首错，落在更早的使用处。最简 `while (c) { look(y); take(y) }`：前端报 `take(y)`，内核报 `look(y)`。SPEC-0976 的随机差分 2000 个程序里剩下的 4 个区间不同都属此类，`general_borrow_for` 中也记为已知差异。

## 2. 范围

1. `graph::back_edges`：深度优先遍历中指向栈上块的边（投影的结构化循环可归约，即循环体回到循环头的边）；`graph::first_round_entries`：忽略这些回边的入口状态，即首轮状态。`flow_entries` 改为共用同一实现，行为不变。
2. 新入口 `ownership::check_flow_in_loop_order`：与 `check_flow` 判定相同，只重选拒绝位置（`ownership/loop_order.rs`）：
   - 首轮有拒绝：取其中区间最前者（前端不再检查回边）；
   - 否则拒绝只来自回边：因不可用被拒绝（`MOVE_UNAVAILABLE`、`LOAN_UNAVAILABLE`）的值，改报在**包含该使用的**自然循环内、同块中其后没有重新初始化的移出处（跳出循环的路径不在自然循环内；循环头首轮为空的值即循环体内声明的临时值不映射，其连带拒绝由根因的映射报告）；码沿用被拒绝的那次使用；多个候选按（移出处，使用处）取最前；
   - 需要联合路径见证时沿用 `check_flow` 的结果。
3. 投影的 `KernelProjection::check` 改用新入口。

`check_flow` 不变：它按区间取首错的合同由 `scripts/loan_kernel/rust` 中独立的 Python oracle 对照，重选位置放在它之上，不改 oracle。

## 3. 非目标与已知剩余

- 不改变任何判定；不改 `check_flow` 与 oracle。
- 同一值在循环体中被多次移出、跨块重新赋值时（如分支里移出后两个分支各自重新赋值，复审 x3、nb1），不做跨块细分，仍可能报在较早的移出处。
- 随机差分种子 2000–5999 剩 4 个区间不同（0976 构建在同一批种子上为 11 个），都涉及立即执行 lambda 中对已移出值的捕获（如 `eat(y); run({ eat(b); eat(y) })`），属下一类，另行处理。

## 4. 验收

- [x] 先写失败测试：`general_loop_order` 两个测试（回边移出处、首轮错误遮蔽回边；含跳出循环与同块重新赋值两例），修复前失败；期望位置逐例用 `kovenc check` 的前端诊断核对。
- [x] 内核单元测试：循环体至多三步、出口至多一步的 160 种组合上，`check_flow_in_loop_order` 与 `check_flow` 的判定与失败种类全同；位置用例单独断言。
- [x] `general_borrow_for` 原记为已知差异的用例改为前端位置（@78）。
- [x] 全仓门禁零分歧；随机差分种子 0–1999 区间不同 4 → 0。

## 5. 验证记录

| 验收项 / 命令 | 结果 | 说明 |
|---|---|---|
| `cargo test -p lang-frontend-kernel` | 226 passed | 含新单元测试 2 项 |
| `cargo test`（`scripts/loan_kernel/phase2_replay`） | 539 passed | — |
| `cargo test`（`scripts/loan_kernel/rust`） | 124 passed | `check_flow` 与 oracle 不变 |
| `cargo test -p lang-cli --test ownership_shadow_cli` | 8 passed | — |
| `cargo clippy -p lang-frontend-kernel -p lang-frontend --all-targets -D warnings`、`cargo fmt --check` | 通过 | — |
| 全仓门禁 `check_ownership_shadow.py` | files=789、functions=2273、agree=2259、out_of_scope=14、divergences=0 | — |
| 随机差分种子 0–1999 | failures=0（0976：4） | compared_f 506 → 510 |
| 随机差分种子 2000–5999 | failures=4（0976 构建：11） | 均为 lambda 捕获类，见第 3 节；复审修正后种子 0–5999 合计仍为这 4 个 |
| 变异：不重选；跳过首轮；忽略同块重新初始化；不限包含使用的循环；整图当循环；取最后的移出处；首轮保留回边 | 7 项全部被捕获 | — |
| 第一次实现（直接改 `check_flow`） | 放弃 | 使离线 oracle 对照的两个用例失败；改为在其上新增入口 |
| 新上下文复审 | 1 项回退、1 项注释与实现不符，均已修正并先写失败测试 | ① 移出处跨循环取最前，使第二个循环的拒绝报到第一个循环的移出处（0976 一致、0978 分歧）：改为只取包含被拒绝使用的自然循环；② 同块“移出、重新赋值、再移出”仍取第一次移出：改为同块其后有重新初始化的移出不计，不再看块出口状态。另按建议预建前驱表。复审 45 个探针在修正后：0976 分歧 30 个中 29 个一致，余 x3（第 3 节已知）；无新增分歧 |
| 第二轮复审 | 无回退；1 项次要（0976 同样分歧），已修正并先写失败测试 | 循环体内临时值的连带拒绝（`look(y); val t = y; y = t; take(y)`）被映射到临时值的移出处：改为循环头首轮为空的值不映射。变异“映射临时值”被捕获。复审探针 59 个：0976 分歧 41 个中 39 个一致，余 x3、nb1（跨块重新赋值）；无新增分歧。合入最新 main（#872）后全部复验通过，前端所有权测试 955 passed |

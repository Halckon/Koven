# SPEC-1004：所有权影子中循环之后的代码见一轮循环体的移出

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：维护内核循环报告次序时 · **唯一真源**：本切片的范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 2（所有权检查）；只改内核循环报告次序入口的首轮状态与投影中 `loop` 的块结构，不改 `check_flow` 与前端判定 |
| 语言规范 | 不改变 Guide |
| 批准依据 | 2026-12-14 用户同意门禁之后依次收敛范围外与已知内核更严、区间差异 |
| 前置 Spec | [SPEC-0978](0978-ownership-shadow-loop-report-order.md)、[SPEC-0996](0996-ownership-shadow-loop-body-lambda-errors.md)、[SPEC-1003](1003-ownership-shadow-possibly-moved-inout-name.md) |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

SPEC-0978 的首轮忽略全部回边：循环之后的代码也只见到循环前的状态。前端的循环出口状态却是循环前状态并上循环体走一遍后的状态（`check_maybe_loop` 合并 next、break、continue）。与状态无关的拒绝因此先在首轮报出、位置不同：`val r = R(1); while (c) { if (c) { take(r) } }; poke(&r)`，前端报移出处与名称 `r`（L0131），内核首轮根仍可用，报不可变在 `&`（SPEC-1003 第 3 节记下的剩余）。

## 2. 范围

- `ownership::loop_order` 以 `round_entries` 取代 `graph::first_round_entries`：回边不回到循环头，而把回边源的出状态经循环头的转移送往循环头在循环区域（同一循环头的全部自然循环）之外的后继，即循环出口。循环头与循环体的入口仍是首轮状态；`break` 分支在循环体内按首轮状态；嵌套循环逐层组合，随后的循环看到前一个循环的出口状态。
- 首轮有拒绝时照常取区间最前者，循环之后的不可用拒绝因此报在使用处（前端在回边移出处与循环之后的使用处都报，两者都在前端诊断中）。
- `graph::first_round_entries` 不再使用，删去；`check_flow`、离线 oracle 与 `flow_entries` 不变。
- 投影中 `loop` 的循环头单独成块、只通往循环体（复审发现）：`loop` 没有条件出口，前端的出口状态只有首轮的 `break` 状态；原先循环体开头的 `if (c) { break }` 落在循环头块中，其 `break` 分支被当成循环头的出口而见到回边状态。空块不改变判定。

## 3. 非目标与已知剩余

- 不改前端。前端出口状态只并一轮循环体；内核循环之后不再迭代，与之一致。
- SPEC-0996 第 3 节的已知剩余不变。
- 条件跨多块的 `while`（`while (c && d)`、`while (c || d)`、`while (if (c) d else false)`）：条件为假的出口不是循环头的直接后继，循环之后仍只见首轮状态，`poke(&r)` 报不可变在 `&` 而前端先报名称处不可用（span-differs）。本切片之前即如此；修正需要内核知道条件块的范围，由 [SPEC-1006](1006-ownership-shadow-multi-block-loop-condition.md) 解决。

## 4. 验收

- [x] 先写失败测试：`general_loop_order::code_after_a_loop_sees_the_moves_of_one_iteration`，修复前第一例失败（报 `LOAN_IMMUTABLE` @82 而非 `LOAN_UNAVAILABLE` @83）。用例：回边移出后循环之后的 `&r`（三种形态）、外层循环体内内层循环之后的 `&r`；对照：`break` 分支、同块重新赋值、另一个值的不可变在先。期望位置逐例用 `kovenc check` 的前端诊断核对。
- [x] SPEC-1003 记下的已知差异改为前端位置；`general_loop_order`、`general_control_jumps` 三例由回边移出处改为循环之后的使用处（前端两处都报，逐例核对）。
- [x] 复审发现 `loop { if (c) { break }; take(r) }; look(r)` 在本切片后由一致变为 span-differs（内核报循环之后的 `look(r)`，前端只报回边移出处）。补失败测试 `general_loop_order::a_loop_statement_exits_only_through_break`（修复前第一例报 `LOAN_UNAVAILABLE` @75），修复投影中 `loop` 的块结构。
- [x] 全仓门禁零分歧；随机差分不新增失败。

## 5. 验证记录

| 验收项 / 命令 | 结果 | 说明 |
|---|---|---|
| `cargo test -p lang-frontend-kernel` | 227 passed | — |
| `cargo test`（`scripts/loan_kernel/phase2_replay`） | 543 passed | 修复前新测试失败 |
| `cargo test -p lang-frontend --lib ownership_checking` | 963 passed | — |
| `cargo test -p lang-cli --test ownership_shadow_cli` | 8 passed | — |
| `cargo clippy -p lang-frontend-kernel -p lang-frontend -p lang-cli --all-targets -D warnings`、`cargo fmt --check` | 通过 | — |
| 全仓门禁 `check_ownership_shadow.py` | files=789、functions=2273、agree=2259、out_of_scope=14、divergences=0 | — |
| 随机差分种子 0–5999 | failures=0 | 与 SPEC-0996、SPEC-1003 合流后相同 |
| 循环之后探针 12 个（`twoi(&r, …)`、嵌套循环、随后的循环、`break`/`continue`、重新赋值） | 12 个一致 | — |
| 变异测试 4 个 | 2 个被抓（不重定向：回放 4 失败；送往循环头全部后继：内核 2、回放 8 失败），2 个存活 | 存活两项对可投影程序不可观察：跳过循环头转移——循环头只有条件求值，条件中的移出在首轮出口已为空，合流后的“空/可能”在同一位置报同一码；只取单条自然循环——循环头的后继只有循环体入口（在每条自然循环内）与出口，区域并与否不改变出口判定 |
| 复审修复（`loop` 循环头单独成块）后合流顶端 | 内核 227、回放 547、前端 963、影子 CLI 8 通过；门禁 0 分歧；随机差分 failures=0 | 与 SPEC-1005、SPEC-1006 同批；复审复核 98 个探针一致 |

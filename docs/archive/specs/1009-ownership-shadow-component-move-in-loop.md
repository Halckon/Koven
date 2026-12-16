# SPEC-1009：所有权影子中循环内的分量移出

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：维护分量移出投影时 · **唯一真源**：本切片的范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 2（所有权检查）；只删投影的一处范围外闸门，不改内核与前端 |
| 语言规范 | 不改变 Guide |
| 批准依据 | 2026-12-14 用户同意门禁之后依次收敛范围外与已知内核更严、区间差异 |
| 前置 Spec | [SPEC-1008](1008-ownership-shadow-borrow-local-element-move.md)、[SPEC-0978](0978-ownership-shadow-loop-report-order.md) |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

循环内消费移动专属的成员或元素（`while (c) { eat(h.r) }`）时，投影报告范围外（`general: moves a component inside a loop`）。这道闸门的理由是：前端在循环首轮已有诊断时不报回边上的移出，而内核当时总是取流上区间更靠前的拒绝。SPEC-0978 让内核在首轮有拒绝时取首轮的拒绝，这个理由已经不成立。分量移出只要可达，就会在首轮被拒绝。

全仓语料中被这道闸门挡住的真实函数（`p25_linked_iter` 的链表遍历）和闸门测试的四个用例，在去掉闸门后都与前端一致。随机差分（种子 0–1999）在没有这道闸门时 failures=0。

## 2. 范围

- 投影：`reject_component_move` 不再因为处在循环内而报告范围外，其余条件（临时值根、借用根、字段与元素混合的链等）不变。
- 测试：`general_component_moves::component_moves_inside_loops_stay_out_of_scope` 改为逐例判定 `component_moves_inside_loops_are_reported_in_the_first_round`（四个旧例加上分支里的回边移出）。`ownership_shadow_cli` 的确定性报告测试原来用循环内的分量移出作为范围外夹具，改用循环体内的借用局部（前端 L0164）。

## 3. 非目标

- 不改内核与前端。

## 4. 验收

- [x] 改写后的判定测试期望值逐例用 `kovenc check` 的前端诊断核对（L0132 的位置）。
- [x] 全仓门禁零分歧；随机差分不新增失败，范围外减少。

## 5. 验证记录

| 验收项 / 命令 | 结果 | 说明 |
|---|---|---|
| `cargo test`（`scripts/loan_kernel/phase2_replay`） | 550 passed | 未改测试时旧闸门测试按预期失败 |
| `cargo test -p lang-frontend --lib ownership_checking` | 963 passed | — |
| `cargo test -p lang-cli --test ownership_shadow_cli` | 8 passed | 夹具改为循环体内借用局部 |
| `cargo clippy -p lang-frontend-kernel -p lang-frontend -p lang-cli --all-targets -D warnings`、`cargo fmt --check` | 通过 | 内核未改，未重跑内核测试 |
| 全仓门禁 `check_ownership_shadow.py --jobs 4` | functions=2274、agree=2263、out_of_scope=11、divergences=0 | `p25_linked_iter` 的 `sum` 转为一致 |
| 随机差分种子 0–5999 | failures=0；范围外 2820→2676，对照函数 2821→2965 | — |
| 新上下文复审 | 49 个探针全部一致 | 各类循环、嵌套、字段链与元素、形参根种类、与回边移出的次序、分支与 break/continue/return、借用局部与 lambda |

# SPEC-1006：所有权影子中经多块循环条件的循环出口

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：维护内核循环报告次序或投影的循环降级时 · **唯一真源**：本切片的范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 2（所有权检查）；只改内核循环报告次序入口的首轮出口状态与投影登记的循环结构，不改 `check_flow` 与前端判定 |
| 语言规范 | 不改变 Guide |
| 批准依据 | 2026-12-14 用户同意门禁之后依次收敛范围外与已知内核更严、区间差异 |
| 前置 Spec | [SPEC-1004](1004-ownership-shadow-after-loop-state.md)、[SPEC-0996](0996-ownership-shadow-loop-body-lambda-errors.md) |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

SPEC-1004 把回边源的出状态经循环头一块送往循环出口。条件跨多块时（`while (c && d)`、`while (c || d)`、`while (if (c) d else false)`），条件为假的出口不是循环头的直接后继，循环之后仍只见首轮状态：`val r = R(1); while (c && d) { if (c) { take(r) } }; poke(&r)`，前端先在名称 `r` 报不可用（L0131），内核报不可变在 `&`（L0134），区间不同。SPEC-1004 第 3 节记下了这项剩余。

## 2. 范围

- 内核 `ownership::check_flow_in_loop_order(input, quiet, bodies)` 增加 `bodies`：（循环头，循环体入口）对。登记了的循环，回边状态从循环头出发，在循环区域内、不经循环体入口可到达的块（循环条件）中合流求值，送往其中各块在区域外的后继。未登记的循环与原先相同，只经循环头一块。
- 投影在降级 `while`、`for`、`loop` 时登记（循环头，循环体入口）；lambda 体的输入各自登记。`loop` 的循环头只通往循环体入口，条件为空，不经条件出口（与 SPEC-1004 的复审修复一致）。
- `check_flow`、离线 oracle 与 `flow_entries` 不变；只影响拒绝位置，不改变判定。

## 3. 非目标与已知剩余

- 不改前端。
- SPEC-0996 第 3 节的已知剩余不变。

## 4. 验收

- [x] 先写失败测试 `general_loop_order::code_after_a_loop_sees_moves_through_a_multi_block_condition`：`&&`、`||`、`if` 表达式三种条件，修复前报 `LOAN_IMMUTABLE`（在 `&`），期望为前端的名称处 `LOAN_UNAVAILABLE`。期望位置逐例用 `kovenc check` 的前端诊断核对。
- [x] 全仓门禁零分歧；随机差分不新增失败。

## 5. 验证记录

| 验收项 / 命令 | 结果 | 说明 |
|---|---|---|
| `cargo test -p lang-frontend-kernel` | 227 passed | 1004+1005+1006 合流顶端，已合 main |
| `cargo test`（`scripts/loan_kernel/phase2_replay`） | 547 passed | 修复前新测试失败 |
| `cargo test -p lang-frontend --lib ownership_checking` | 963 passed | — |
| `cargo test -p lang-cli --test ownership_shadow_cli` | 8 passed | — |
| `cargo clippy -p lang-frontend-kernel -p lang-frontend -p lang-cli --all-targets -D warnings`、`cargo fmt --check` | 通过 | — |
| 全仓门禁 `check_ownership_shadow.py --jobs 4` | files=789、functions=2274、agree=2262、out_of_scope=12、divergences=0 | 单次 `kovenc check` 峰值 RSS ≤ 58 MB |
| 随机差分种子 0–5999 | failures=0 | — |
| 变异测试 | 投影不传 `bodies` 时新测试失败（报 `LOAN_IMMUTABLE` @90） | — |
| 新上下文复审 | 23 个新探针（`&&`/`||`/条件内移出与 `return`、嵌套循环、多条回边、带 provider 的 `for`、lambda 体内）与上轮 98 个探针全部一致或范围外 | `do-while`、带标签跳转语法不支持，未测 |

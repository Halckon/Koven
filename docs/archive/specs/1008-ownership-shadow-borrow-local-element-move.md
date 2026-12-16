# SPEC-1008：所有权影子中以移动专属元素下标为初值的借用局部

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：维护借用局部投影时 · **唯一真源**：本切片的范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 2（所有权检查）；只改投影对 `borrow val` 的分派，不改内核与前端 |
| 语言规范 | 不改变 Guide |
| 批准依据 | 2026-12-14 用户同意门禁之后依次收敛范围外与已知内核更严、区间差异 |
| 前置 Spec | [SPEC-1007](1007-ownership-shadow-move-only-field-writes.md) |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

`borrow val l = xs[0]` 的初值不是字段链或借用调用，投影报告范围外（`general: borrow local initializer`）。随机差分中它是第二多的范围外原因：SPEC-1007 之后种子 0–5999 的 3336 个范围外中有 738 个，生成器的借用局部初值之一是 `xs[0]`。

前端对这一形态不建借用局部，按普通 `val` 处理：尝试移出元素，在下标表达式报 L0136（借用形参亦然）；根不可用时先在根名报 L0131。此后的名称是拥有值（`take(l); look(l)` 报 L0131）。普通 `val l = xs[0]` 的投影已与前端一致。

## 2. 范围

- 投影：`borrow val` 的初值去括号后是下标表达式、声明类型为移动专属、且不在循环体内时，改走普通 `val` 声明（元素移出由 `reject_component_move` 投影为 `Op::MoveComponent { element: true }`）。
- 维持原状：Copyable 元素与元素的字段链（前端 L0162 “需要稳定来源”，仍为 `borrow local initializer`）；循环体内（前端 L0164，仍为 `borrow local inside a loop`）。Map 下标改走普通 `val` 后仍与前端一致（L0136）。

## 3. 非目标与已知剩余

- 不改内核与前端。
- `borrow local inside a loop`（随机差分 863 个）对应前端 L0164“借用路径尚无终止证明”，是前端实现的限制而非语言语义，不在影子中收敛。

## 4. 验收

- [x] 先写失败测试 `general_borrow_locals::a_borrow_local_of_a_move_only_element_is_an_element_move`（L0136 四例、根不可用 L0131 一例；L0162 两例与循环体内一例仍为范围外），修复前报告范围外。期望位置逐例用 `kovenc check` 的前端诊断核对。
- [x] 全仓门禁零分歧；随机差分不新增失败，范围外减少。

## 5. 验证记录

| 验收项 / 命令 | 结果 | 说明 |
|---|---|---|
| `cargo test -p lang-frontend-kernel` | 227 passed | — |
| `cargo test`（`scripts/loan_kernel/phase2_replay`） | 550 passed | 修复前新测试报告范围外 |
| `cargo test -p lang-frontend --lib ownership_checking` | 963 passed | — |
| `cargo test -p lang-cli --test ownership_shadow_cli` | 8 passed | — |
| `cargo clippy -p lang-frontend-kernel -p lang-frontend -p lang-cli --all-targets -D warnings`、`cargo fmt --check` | 通过 | — |
| 全仓门禁 `check_ownership_shadow.py --jobs 4` | files=789、functions=2274、agree=2262、out_of_scope=12、divergences=0 | — |
| 随机差分种子 0–5999 | failures=0；范围外 3336→2820，对照函数 2305→2821 | `borrow local initializer` 清零 |
| 新上下文复审 | 50 个探针全部一致或范围外 | 容器种类、可空元素、根可用性、`l` 的后续使用、lambda 与分支内、循环内（L0164）、L0162 形态 |

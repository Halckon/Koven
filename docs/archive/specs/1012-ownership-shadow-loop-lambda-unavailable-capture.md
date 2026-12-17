# SPEC-1012：所有权影子中循环内 lambda 的首轮不可用捕获

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：维护 lambda 合并判定或循环报告次序时 · **唯一真源**：本切片的范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 2（所有权检查）；内核新增一个报告轮次的入口（判定不变），投影的合并判定改用它 |
| 语言规范 | 不改变 Guide |
| 批准依据 | 2026-12-14 用户同意门禁之后依次收敛范围外与已知内核更严、区间差异 |
| 前置 Spec | [SPEC-1011](1011-ownership-shadow-captured-field-writes.md)、[SPEC-0990](0990-ownership-shadow-capture-check-order.md)、[SPEC-0978](0978-ownership-shadow-loop-report-order.md) |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

SPEC-1011 的随机差分暴露了一个原有的 span-differs（种子 3183）：

```
val y = Res(1); eat(b); while (c) { run({ eat(y); look(b) }) }
```

前端只在 `b` 的首次引用处报 L0131，不检查这个 lambda 的体（SPEC-0990）。但 SPEC-0990 的合并规则排除了循环内形成的 lambda，理由是区间内的拒绝可能来自上一轮。于是投影仍合并体内 `eat(y)` 的拒绝，那个位置更靠前。这个规则对回边情形成立（move 捕获在形成处移出，到下一轮不可用），但当捕获在**首轮**就已不可用时（先前的移出在循环之前、在同一轮更早处、或在更早的分支中），前端在首轮同样不查体。

## 2. 范围

- 内核：`loop_order::reorder` 另返回所选拒绝是否来自首轮（首轮有拒绝时为 true；回边改报、保留不动点首错时为 false；没有循环时为 true）。新增 `ownership::check_flow_in_loop_order_with_round`，返回判定与这个标记；`check_flow_in_loop_order` 委托给它，判定与位置都不变。
- 投影：`Lambda.formed` 总是记录区间，新增 `looped`。`Projection::check` 中，循环内形成的 lambda 只在外层的不可用拒绝来自首轮时，才忽略其体的拒绝。
- 测试：`general_lambda_bodies::a_lambda_with_an_unavailable_capture_is_not_checked` 增加首轮三例（循环前、同轮更早、分支中）与回边对照一例；内核 `loop_order` 单元测试 `the_round_flag_tells_first_round_rejections_from_back_edge_ones`。

## 3. 非目标

- 不改内核的判定与拒绝位置，不改前端。

## 4. 验收

- [x] 先写失败测试（首轮三例修复前报体内的 `MOVE_BORROWED`），期望值逐例用 `kovenc check` 的前端诊断核对。原有的循环内 move lambda 两例（回边）保持不变。
- [x] 全仓门禁零分歧；随机差分 failures=0（含种子 3183）。

## 5. 验证记录

| 验收项 / 命令 | 结果 | 说明 |
|---|---|---|
| `cargo test -p lang-frontend-kernel` | 228 passed | 新增首轮标记单元测试 |
| `cargo test`（`scripts/loan_kernel/phase2_replay`） | 552 passed | 修复前首轮三例失败 |
| `cargo test -p lang-frontend --lib ownership_checking` | 963 passed | — |
| `cargo test -p lang-cli --test ownership_shadow_cli` | 8 passed | — |
| `cargo clippy -p lang-frontend-kernel -p lang-frontend -p lang-cli --all-targets -D warnings`、`cargo fmt --check` | 通过 | — |
| 全仓门禁 `check_ownership_shadow.py --jobs 4` | functions=2274、agree=2263、out_of_scope=11、divergences=0 | — |
| 随机差分种子 0–5999 | failures=0；对照函数 3190、范围外 2451（SPEC-1010 之后为 2558） | 种子 3183 转为一致 |
| 新上下文复审 | 30 个探针全部一致或范围外 | 嵌套循环、for/loop/复合条件、同循环多个 lambda、回边对照、quiet 循环、循环内嵌套 lambda、循环后使用 |

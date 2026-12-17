# SPEC-1003：所有权影子中可能移出的 `&` 实参先报不可用

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：维护内核借用实参的拒绝次序时 · **唯一真源**：本切片的范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 2（所有权检查）；只改内核借用实参的拒绝次序，不改前端判定 |
| 语言规范 | 不改变 Guide |
| 批准依据 | 2026-12-14 用户同意门禁之后依次收敛范围外与已知内核更严、区间差异 |
| 前置 Spec | [SPEC-0976](0976-ownership-shadow-fuzz-and-argument-names.md)、[SPEC-0978](0978-ownership-shadow-loop-report-order.md) |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

编号说明：0991 起已被其他工作线占用，本切片取 1003。

## 1. Goal

带 `&` 的实参，前端先在名称处判定可用（L0131），之后才判可写（L0134）。SPEC-0976 只在根确定移出时让内核先报不可用：当时内核的合流状态区分不了分支合流与循环回边，而回边带来的可能移出前端按首轮（根仍可用）先报不可变。于是分支合流后的可能移出 `val r = R(1); if (c) { take(r) }; poke(&r)` 前端报 L0131 在 `r`，内核报不可变在 `&`。这是随机差分剩下的 s3212（循环内 `while (pick(c)) { val t = b; break }` 后的 `&b`）。

## 2. 范围

- 内核 `ownership::loan`：带名称区间的实参，根不是确定可用（确定移出或可能移出）时都先报不可用（`LOAN_UNAVAILABLE`，报在名称处）。
- 依据：投影走 `check_flow_in_loop_order`（SPEC-0978），首轮忽略回边，首轮中的可能移出只来自分支合流；首轮根仍可用的 `&` 实参在首轮已报不可变，回边带来的可能移出不会越过它。无回边时首轮即不动点。

## 3. 非目标与已知剩余

- 不改前端，不改 `check_flow` 以外的转移。
- 已知仍不同（改动前同样不同）：回边带来的可能移出在**循环之后**的 `&r`（`while (c) { look(r); if (c) { take(r) } }; poke(&r)`）。前端检查循环之后的代码用汇合了循环体效果的状态，报移出处与名称；内核首轮对循环之后的代码也忽略回边，根仍可用，先报不可变。属 SPEC-0978 首轮模型的边界，由 [SPEC-1004](1004-ownership-shadow-after-loop-state.md) 处理（含外层循环体内、内层循环之后的嵌套形态）。

## 4. 验收

- [x] 先写失败测试：`general_inout::a_possibly_moved_root_passed_inout_is_reported_at_its_name_before_writability`，修复前第一例失败（报 `LOAN_IMMUTABLE` @59 而非 `LOAN_UNAVAILABLE` @60）。用例：`if` 合流、`break` 跳出循环后合流、循环体内 `if` 合流、可能移出的根上的不可写字段 `&h.q`、同一调用两个 `&r`、前置共享实参；对照：移出后跳出循环（首轮根可用，照报不可变）；已知差异：循环之后的 `&r`。期望位置逐例用 `kovenc check` 的前端诊断核对。原记为已知差异的 `general_inout` 用例移入此测试并改为前端位置。
- [x] 全仓门禁零分歧；随机差分不新增失败，s3212 消除。

## 5. 验证记录

| 验收项 / 命令 | 结果 | 说明 |
|---|---|---|
| `cargo test -p lang-frontend-kernel` | 226 passed | — |
| `cargo test`（`scripts/loan_kernel/phase2_replay`） | 541 passed | 修复前新测试失败 |
| `cargo test -p lang-frontend --lib ownership_checking` | 963 passed | — |
| `cargo test -p lang-cli --test ownership_shadow_cli` | 8 passed | — |
| `cargo clippy -p lang-frontend-kernel -p lang-frontend -p lang-cli --all-targets -D warnings`、`cargo fmt --check` | 通过 | — |
| 全仓门禁 `check_ownership_shadow.py` | files=789、functions=2273、agree=2259、out_of_scope=14、divergences=0 | — |
| 随机差分种子 0–5999 | failures=1（改动前 2） | s3212 消除；余 s5929，由 SPEC-0996 处理 |
| 变异测试 2 个（恢复只判确定移出、去掉名称区间条件） | 2/2 被抓 | 前者回放测试失败，后者内核单测失败 |
| 新上下文复审 | 通过；116 个探针（104 个进入对照）50 个分歧变一致、0 个回退；种子 20000–22999 新旧相同、failures=0 | 余下 2 个分歧均为第 3 节“循环之后的 `&r`”（含外层循环体内、内层循环之后的嵌套形态），由 SPEC-1004 处理 |

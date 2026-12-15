# SPEC-0996：所有权影子中循环体内 lambda 体出错时不报回边

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：维护内核循环报告次序或投影的合并判定时 · **唯一真源**：本切片的范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 2（所有权检查）；只改内核循环报告次序入口与投影的合并判定，不改 `check_flow` 与前端判定 |
| 语言规范 | 不改变 Guide |
| 批准依据 | 2026-12-14 用户同意门禁之后依次收敛范围外与已知内核更严、区间差异 |
| 前置 Spec | [SPEC-0978](0978-ownership-shadow-loop-report-order.md)、[SPEC-0990](0990-ownership-shadow-capture-check-order.md) |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

编号说明：0991 起已被其他工作线占用，本切片取 0996。

## 1. Goal

前端只用循环前的状态检查一次循环体；循环体有错误（含其中形成的 lambda 的体）时，不再做回边检查。投影把循环内形成的 lambda 的体作为独立输入，外层输入不知道它被拒绝，仍按 SPEC-0978 把回边造成的不可用报在移出处。例如 `while (c) { eat(b); run({ eat(y) }) }`：前端只报体内移出共享捕获 `y`（L0133），内核报更早的 `eat(b)`（下一轮再次移出）。这是 SPEC-0990 第 3 节记下的随机差分 s5929。

## 2. 范围

前端规则（`check_loop_backedge`）：每个体内无错的循环，在回边上对状态中已移出、且在循环头之后仍活跃的值报在移出处，**包括在该循环之前移出的值**；体有错的循环不做此检查。所以外层循环体中 lambda 出错时，外层不报，但其中体内无错的内层循环仍会报此前在外层的移出。

- 内核 `ownership::check_flow_in_loop_order(input, quiet)` 增加 `quiet`：体内另有输入报了拒绝的循环的头。同一循环头的全部自然循环（`continue` 产生多条回边）合为该循环的体。因不可用被拒绝的值，若经由的循环（包含被拒绝的使用、该值在循环头首轮活跃的自然循环）中有安静循环：
  - 安静循环内有不安静的内层循环、其循环头首轮已见该值不可用时（前端的内层回边检查会报），连同安静循环一起找移出处；否则只在不安静的经由循环里找；
  - 找到则照 SPEC-0978 报在移出处，找不到则不报（只来自安静循环的回边）。
  - 有拒绝不报且没有映射时，取余下拒绝中区间最前者，全部不报时接受。`quiet` 为空时与原先完全相同。首轮（忽略回边）已有拒绝时照常先报。需要联合路径见证时沿用 `check_flow` 的结果，不应用 `quiet`。
- 投影 `Projection` 的 lambda 输入记录形成处词法外层的循环头（嵌套 lambda 沿用其外层 lambda 的）；`check` 先检查各 lambda 体，把体被拒绝的 lambda 的这些循环头作为 `quiet` 交给外层。按词法循环头而不是按形成块所在的自然循环判定，`break`/`return` 分支里形成的 lambda 与带 `continue` 的循环同样适用。
- `check_flow` 与离线 oracle 不变。

## 3. 非目标与已知剩余

- 不改前端。循环体内非 lambda 的错误已由首轮检查先报，无需此规则。
- 随机差分种子 0–5999 剩 1 个区间不同：s3212（分支合流后可能移出的根作 `&b` 实参，SPEC-0976 第 3 节已记录）。
- 第二版复审记下的已知剩余（改动前后相同，非回退）：
  - lambda 体内循环中的嵌套 lambda 出错：各 lambda 体自身按 `quiet` 为空检查，嵌套 lambda 的循环头只记外层函数的，lambda 体自己的循环不静默；
  - `while` 条件中的 lambda 出错：前端在条件求值前计数，投影的条件在进入循环之前，不算进该循环（`for` 的 source 总在循环体之前，实测一致）；
  - 救回不看活跃性：内层循环之后该值被重新赋值、前端内层不报时，内核仍报更早的移出；
  - 救回取安静循环内最早的移出，跨块重新赋值不细分（同 SPEC-0978）。

## 4. 验收

- [x] 先写失败测试：`general_lambda_bodies::a_loop_whose_lambda_body_fails_skips_the_back_edge_check`，修复前第一例失败（报 @64 而非 @78）。用例：循环体内 lambda 体出错时只报体内错误；对照：体无错时照常报回边；出错的 lambda 在内层循环时外层回边也不报；出错的 lambda 在另一个循环时前一个循环照常报；复审补充的体内无错内层循环照常报此前的移出、移出前内层循环的读取不报、`break` 分支与 `continue` 循环、移出在无错内层循环中（第一版实现上 4 例失败）。期望位置逐例用 `kovenc check` 的前端诊断核对。
- [x] 内核单元测试 `loop_order::tests::a_quiet_loop_reports_no_back_edge_rejection`：安静循环接受、非该循环头照常报、首轮拒绝照常报、循环后的使用照常报。
- [x] 全仓门禁零分歧；随机差分种子 0–5999 区间不同 2 → 1。

## 5. 验证记录

| 验收项 / 命令 | 结果 | 说明 |
|---|---|---|
| `cargo test -p lang-frontend-kernel` | 227 passed | — |
| `cargo test`（`scripts/loan_kernel/phase2_replay`） | 541 passed | — |
| `cargo test -p lang-frontend --lib ownership_checking` | 963 passed | — |
| `cargo test -p lang-cli --test ownership_shadow_cli` | 8 passed | — |
| `cargo clippy -p lang-frontend-kernel -p lang-frontend -p lang-cli --all-targets -D warnings`、`cargo fmt --check` | 通过 | — |
| 全仓门禁 `check_ownership_shadow.py` | files=789、functions=2273、agree=2259、out_of_scope=14、divergences=0 | — |
| 随机差分种子 0–5999 | failures=1（SPEC-0990：2） | 余 s3212，见第 3 节 |
| 复审探针 115 个（改动前后两版 `kovenc` 对照） | 42 个分歧变一致，0 个回退 | 余下非一致为范围外、s3212 类与第 3 节已知剩余 |
| 新上下文复审（第一版） | 2 类回退 + 3 类缺口，已先写失败测试并重做 | 第一版按形成块所在的自然循环丢弃回边拒绝：漏了前端体内无错的内层循环仍报此前的移出（回退），`break`/`continue` 下的自然循环不含形成块、移出前内层循环的读取被暴露（缺口）。改为按词法循环头判定、内层循环救回、找不到移出处时不报 |
| 新上下文复审（第二版） | 通过；81 个新探针 27 个分歧变一致、0 个回退；种子 100000–114999 的 6 个失败与基线逐个相同（s3212 类） | 4 类已知剩余记入第 3 节；`Loop` 的文档注释归位 |
| 变异测试 5 个（不救回、不丢弃、只看最内层循环头、`quiet` 恒空、救回不看内层是否静默） | 5/5 被抓 | 每个都让回放测试失败；「不丢弃」同时让内核单测失败 |

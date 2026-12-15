# SPEC-0990：所有权影子中捕获不可用的 lambda 不检查其体

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：维护投影对外层与 lambda 体的合并判定时 · **唯一真源**：本切片的范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 2（所有权检查）；只改投影的合并判定，不改内核与前端判定 |
| 语言规范 | 不改变 Guide |
| 批准依据 | 2026-12-14 用户同意门禁之后依次收敛范围外与已知内核更严、区间差异 |
| 前置 Spec | [SPEC-0978](0978-ownership-shadow-loop-report-order.md)（随机差分剩余的 lambda 捕获类） |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

编号说明：0979 起已被其他工作线按序占用，本切片跳号到 0990。

## 1. Goal

前端在 lambda 形成处先查捕获可用；捕获已移出时报 L0131 在体内的首次引用处，不再检查这个 lambda 的体。其他 lambda、以及捕获可用的 lambda 照常检查体。投影把外层与各 lambda 体作为独立输入、按区间取最前的拒绝，于是 `eat(y); run({ eat(b); eat(y) })` 报在体内更早的 `eat(b)`（移出共享捕获，L0133），前端只报 `eat(y)` 的捕获。SPEC-0978 后随机差分种子 0–5999 剩下的 4 个区间不同中，2 个属此类。

## 2. 范围

`kernel_projection::Projection` 的 lambda 体输入带上该 lambda 表达式的源码区间；`check` 合并判定时，外层因不可用（`MOVE_UNAVAILABLE`、`LOAN_UNAVAILABLE`）被拒绝、且拒绝位置在某个 lambda 区间内时，忽略该 lambda 体的拒绝。该 lambda 体仍照常检查，其范围外、输入无效等非拒绝失败依旧优先。嵌套 lambda 由投影报告范围外，只需考虑外层直接形成的 lambda。循环内形成的 lambda 不适用此规则：区间内的拒绝可能来自上一轮（如 move 捕获在形成处的移出），前端首轮照常检查体。

## 3. 非目标与已知剩余

- 不改内核、不改前端。
- 随机差分种子 0–5999 剩 2 个区间不同：
  - s3212：分支合流后可能移出的根作 `&b` 实参，前端报名称处 L0131，内核报 `&` 处不可变（SPEC-0976 第 3 节已记录的类别，此处由内层 `while` 的 `break` 造成合流）；
  - s5929：循环体中 lambda 的体有错误时，前端视为循环体有错、不再检查回边；外层输入不知道 lambda 体的错误，仍按 SPEC-0978 把回边上的移出报在移出处。需要跨输入传递“循环体内有错误”，留待后续。

## 4. 验收

- [x] 先写失败测试：`general_lambda_bodies::a_lambda_with_an_unavailable_capture_is_not_checked`（捕获失败时体内错误不报；多个体内错误同样不报；对照：失败的捕获属于后一个 lambda 时，前一个 lambda 的体照常报），修复前第一例失败（报 @54 而非 @62）；期望位置逐例用 `kovenc check` 的前端诊断核对。
- [x] 循环内的 move lambda 与 move 闭包局部作为负例：体内错误照常报告。
- [x] 全仓门禁零分歧；随机差分种子 0–5999 区间不同 4 → 2。

## 5. 验证记录

| 验收项 / 命令 | 结果 | 说明 |
|---|---|---|
| `cargo test`（`scripts/loan_kernel/phase2_replay`） | 540 passed | — |
| `cargo test -p lang-frontend --lib ownership_checking` | 963 passed | — |
| `cargo test -p lang-cli --test ownership_shadow_cli` | 8 passed | — |
| `cargo clippy -p lang-frontend -p lang-cli --all-targets -D warnings`、`cargo fmt --check` | 通过 | — |
| 全仓门禁 `check_ownership_shadow.py` | files=789、functions=2273、agree=2259、out_of_scope=14、divergences=0 | — |
| 随机差分种子 0–5999 | failures=2（SPEC-0978：4） | 见第 3 节 |
| 变异：不忽略；忽略所有 lambda 体；循环内也适用 | 均被捕获 | — |
| 第一版测试的一例（`bump(&y)` 写捕获） | 改换 | 投影对体内写捕获报告范围外，不适合作本切片的用例 |
| 新上下文复审 | 1 项回退，已先写失败测试并修正 | 循环中的 move lambda（含闭包局部）：形成处的移出在下一轮不可用，拒绝落在 lambda 区间内，被误当作捕获失败而丢掉体内的拒绝（0978b 一致、0990 分歧）。改为循环内形成的 lambda 不适用此规则；复审探针 t01–t05 全部一致。区分首轮与回边的精确做法需要内核新接口，留待后续 |

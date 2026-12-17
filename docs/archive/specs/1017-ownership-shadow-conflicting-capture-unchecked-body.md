# SPEC-1017：所有权影子中捕获冲突的 lambda 不查体

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：维护投影的合并判定时 · **唯一真源**：本切片的范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 2（所有权检查）；只改投影的合并判定，不改内核与前端 |
| 语言规范 | 不改变 Guide |
| 批准依据 | 2026-12-14 用户同意门禁之后依次收敛范围外与已知内核更严、区间差异 |
| 前置 Spec | [SPEC-0990](0990-ownership-shadow-capture-check-order.md)、[SPEC-1012](1012-ownership-shadow-loop-lambda-unavailable-capture.md) |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

`ib(&h, { val q = Res(2); eat(q); eat(q); look(h) })`：前端在捕获 `h` 的首次引用处报 L0135（与 `&h` 的独占借用冲突），不再检查这个 lambda 的体；内核外层同样在 `h` 处拒绝，但体的输入另报 `eat(q)` 的二次移出，合并判定取位置更靠前者，结果是区间不同。SPEC-1016 复审时由 `onbi(&u, { t -> bump(&u.a) })` 暴露，main 上已存在。

SPEC-0990 只在外层的拒绝是不可用（`MOVE_UNAVAILABLE`、`LOAN_UNAVAILABLE`）时忽略体的拒绝。

## 2. 范围

- `Projection::check`（`verdict.rs`）：外层位于 lambda 区间内的 `LOAN_CONFLICT` 同样视为捕获失败，忽略该 lambda 体及其中嵌套 lambda 体的拒绝；循环内形成的 lambda 仍只在首轮适用（SPEC-1012）。外层输入在 lambda 区间内只有捕获的读取。
- 测试：`general_lambda_bodies::a_lambda_with_a_conflicting_capture_is_not_checked`（3 例冲突不查体：直线、循环内、嵌套；1 例捕获不冲突时体照常检查）。

## 3. 非目标

- 不改内核与前端；其余拒绝码（如 `LOAN_IMMUTABLE`）不变。

## 4. 验收

- [x] 判定测试期望值逐例用 `kovenc check` 的前端诊断核对。撤掉改动后，这个测试失败。
- [x] 全仓门禁零分歧；随机差分不新增失败。

## 5. 验证记录

| 验收项 / 命令 | 结果 | 说明 |
|---|---|---|
| `cargo test`（`scripts/loan_kernel/phase2_replay`） | 556 passed | 撤掉改动后新测试失败 |
| `cargo test -p lang-frontend --lib ownership_checking` | 966 passed | — |
| `cargo test -p lang-cli --test ownership_shadow_cli` | 11 passed | — |
| `cargo clippy -p lang-frontend-kernel -p lang-frontend -p lang-cli --all-targets -D warnings`、`cargo fmt --check`、`check_rust_sizes.py --base origin/main` | 通过 | 内核未改，未重跑内核测试 |
| 全仓门禁 `check_ownership_shadow.py --jobs 4` | functions=2320、agree=2307、out_of_scope=13、divergences=0 | — |
| 随机差分种子 0–5999 | failures=0；范围外 2036（不变） | — |
| 新上下文复审 | 有效探针约 58 个，全部一致 | 前端 `check_lambda` 捕获阶段有任何诊断即不查体；冲突来源、多个捕获、嵌套、循环、move lambda |

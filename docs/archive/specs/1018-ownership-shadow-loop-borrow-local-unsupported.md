# SPEC-1018：所有权影子中循环内借用局部计为前端不支持

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：维护影子对照分类或随机差分生成器时 · **唯一真源**：本切片的范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 2（所有权检查）；只改影子对照的分类与随机差分脚本，不改内核、投影判定与前端 |
| 语言规范 | 不改变 Guide |
| 批准依据 | 2026-12-17 用户同意：循环内借用局部先在影子层面改记为前端不支持、调低生成权重；放开 L0164 另行设计 |
| 前置 Spec | [SPEC-0976](0976-ownership-shadow-fuzz-and-argument-names.md)、[SPEC-1009](1009-ownership-shadow-component-move-in-loop.md) |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

随机差分种子 0–5999 中最大的范围外原因是 `general: borrow local inside a loop`（1141 个）。Guide 10 中 L0164 的定义是“受限借用路径尚无完整 origin/终止证明”：前端对循环体内声明的借用局部一律报 L0164，这些函数前端本身不支持，内核与前端无从对照。把它们记为范围外会掩盖真正的内核缺口，也占去近两成的生成预算。

实验（本 Spec 之前）：对这 1141 个程序逐个运行 `kovenc check`，1139 个前端报了 L0164。另 2 个（种子 1430、2743）的借用局部所在的 lambda 因捕获已不可用而未被前端检查，同样不是前端接受的写法。首个诊断是 L0164 的有 424 个，其余在 L0164 之前另有语义拒绝。

## 2. 范围

- `borrow_local.rs`：闸门原因改为共享常量 `LOOP_BORROW_LOCAL`。
- `shadow.rs` 的 `outcome`：投影因这道闸门放弃、且前端在函数内报告了自身不支持的写法（L0164 等）时，计为 `FrontendUnsupported`；前端没有报告不支持时仍为范围外。
- `scripts/ownership_shadow_fuzz.py`：借用局部的生成概率在词法循环体内（含其中的 lambda）由 0.15 降为 0.015；汇总新增 `frontend_unsupported`，被测函数前端不支持时不计入 `compared_f`。生成器变化使同一种子生成不同的程序，随机差分的基线自本 Spec 起重新记录。
- 测试：`shadow/tests.rs::a_loop_borrow_local_the_frontend_does_not_support_is_not_out_of_scope`；CLI `a_loop_borrow_local_counts_as_frontend_unsupported`，原确定性报告测试改用借用返回来源错误（第 3 组，用户决定保持范围外）作夹具；`test_ownership_shadow_fuzz` 新增稀有度测试与前端不支持计数。

## 3. 非目标

- 不放开 L0164，不改投影对循环内借用局部的处理。放开它属于语言语义变化，按用户决定另写 proposal 并先做内核原型实验。
- 在 L0164 之前另有语义拒绝的函数（约 717 个）仍不对照这些拒绝。

## 4. 验收

- [x] 新测试在撤掉对应改动（分类分支变异、生成器回退）时失败。
- [x] 全仓门禁零分歧；随机差分不新增失败，记录新基线。

## 5. 验证记录

| 验收项 / 命令 | 结果 | 说明 |
|---|---|---|
| `cargo test -p lang-frontend --lib ownership_checking`（含 `shadow` 单元测试） | 967 passed | 分类分支变异时新测试失败 |
| `cargo test -p lang-cli --test ownership_shadow_cli` | 12 passed | 分类分支变异时新测试失败 |
| `python3 -m unittest scripts.tests.test_ownership_shadow_fuzz` | 5 passed | 生成器回退时稀有度与计数测试失败 |
| `cargo test`（`scripts/loan_kernel/phase2_replay`） | 557 passed | — |
| `cargo clippy -p lang-frontend-kernel -p lang-frontend -p lang-cli --all-targets -D warnings`、`cargo fmt --check`、`check_rust_sizes.py --base origin/main` | 通过 | 内核未改，未重跑内核测试 |
| 全仓门禁 `check_ownership_shadow.py --jobs 4` | functions=2320、agree=2308、out_of_scope=12、divergences=0 | 门禁语料没有循环内借用局部 |
| 随机差分种子 0–5999（新基线） | failures=0；compared_f=4562、out_of_scope=918、frontend_unsupported=153 | 旧生成器下为 compared_f=3605、out_of_scope=2036；`borrow local inside a loop` 剩 1 个 |

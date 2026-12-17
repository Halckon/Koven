# SPEC-1015：所有权影子中的多级字段写入

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：维护写入投影时 · **唯一真源**：本切片的范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 2（所有权检查）；只改投影的写入与借用局部登记，不改内核与前端 |
| 语言规范 | 不改变 Guide |
| 批准依据 | 2026-12-14 用户同意门禁之后依次收敛范围外与已知内核更严、区间差异 |
| 前置 Spec | [SPEC-1007](1007-ownership-shadow-move-only-field-writes.md)、[SPEC-1014](1014-ownership-shadow-captured-element-writes.md) |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

多级字段链的赋值（`o.inner.count = 9`）报告范围外（`general: writes into an untracked place`）。main 新增的语料中 `conformance/probes/z36_nested_member_assign.ko` 与 `conformance/programs/enum_resource_custody/main.ko` 都落在这里。

前端的可写性（`is_mutable_place`）自末级向上：字段须为 `var`；容器为普通 class 时只要求根绑定不是 Shared，否则容器本身须可写，一直到一级字段 `r.f1`，它的可写性就是 `f1` 自身的规则。内核按字段身份判定可写规则（同一声明只有一种规则），访问粒度是一级字段。

## 2. 范围

- `write_nested_field`（`write.rs`）：链的有效规则与 `f1` 的规则相同时，投影为对 `f1` 的 `Op::Write`，可写性（L0134）、冲突（L0135）与可用性（L0131）都按 `f1` 判定；末级字段为移动专属时右值照 SPEC-1007 先移入。规则不同报告范围外（`nested field write with a different writability`）。
- `field_arg.rs`：字段符号与声明的查找抽成 `projected_field`，`field_access` 改为按所属类型查找，新增 `member_field_access` 供链的中间级使用。
- `Loan.deep`：借用局部与 `for` 的隐藏 source 借用的来源比所记粒度更深时（`h.c.r` 记为一级字段 `c`），标记为 deep；派生借用沿用父借用。同一根上有仍持有的 deep 借用时，多级写入报告范围外（`nested field write under a deeper borrow`），因为前端按完整路径判定 `h.c.r` 与 `h.c.n` 不重叠。
- 测试：`general_field_writes::a_nested_field_write_is_judged_on_its_first_level_field`（18 例），以及范围外用例中新增 4 例（2 例规则不同、2 例借用来源更深），替换原来的多级字段范围外一例。

## 3. 非目标

- 不改内核与前端。链的有效规则与 `f1` 不同（如 `h.c.k` 中 `k` 为 `val`，或 value 根的 class 字段）仍为范围外。
- 可空根（`h!!.c.n`、智能转换后的 `h.c.n`）与 `for` 绑定为根的链不变。

## 4. 验收

- [x] 判定测试期望值逐例用 `kovenc check` 的前端诊断核对。撤掉投影改动时测试失败；去掉 deep 闸门时范围外测试失败。
- [x] 全仓门禁零分歧，z36 与 enum_resource_custody 转为一致；随机差分不新增失败。

## 5. 验证记录

| 验收项 / 命令 | 结果 | 说明 |
|---|---|---|
| `cargo test`（`scripts/loan_kernel/phase2_replay`） | 555 passed | 先写的测试在实现前失败；去掉 deep 闸门时范围外测试失败 |
| `cargo test -p lang-frontend --lib ownership_checking` | 966 passed | — |
| `cargo test -p lang-cli --test ownership_shadow_cli` | 11 passed | — |
| `cargo clippy -p lang-frontend-kernel -p lang-frontend -p lang-cli --all-targets -D warnings`、`cargo fmt --check`、`check_rust_sizes.py --base origin/main` | 通过 | 内核未改，未重跑内核测试 |
| 全仓门禁 `check_ownership_shadow.py --jobs 4` | functions=2320、agree=2307、out_of_scope=13、divergences=0 | 范围外 15→13（z36、enum_resource_custody 转为一致） |
| 随机差分种子 0–5999 | failures=0；范围外 2036（不变） | 生成器不产生多级字段写 |
| 新上下文复审 | 约 280 个进入对照的探针全部一致 | 借用持有交互、可写规则组合、控制流与 lambda、移动专属末级字段 |

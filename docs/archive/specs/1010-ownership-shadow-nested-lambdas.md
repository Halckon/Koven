# SPEC-1010：所有权影子中的嵌套 lambda

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：维护闭包捕获投影时 · **唯一真源**：本切片的范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 2（所有权检查）；只改投影的捕获收集，不改内核与前端 |
| 语言规范 | 不改变 Guide |
| 批准依据 | 2026-12-14 用户同意门禁之后依次收敛范围外与已知内核更严、区间差异 |
| 前置 Spec | [SPEC-1009](1009-ownership-shadow-component-move-in-loop.md) |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

有捕获的 lambda 体内再出现 lambda（`run({ run({ look(h) }) })`）时，捕获收集报告范围外（`general: nested lambda in a lambda`）。SPEC-1009 之后，随机差分种子 0–5999 的 2676 个范围外中有 719 个属于这一原因，是第二多的原因。

捕获收集按源码区间扫描 lambda 内的全部名称，内层 lambda 的引用已经并入外层的捕获集合。外层体由 `lambda_body` 单独投影，体内的内层 lambda 再按 lambda 规则处理：体内的捕获是借用绑定，内层移出它报 L0133，内层逃逸报 L0137。实测这些都与前端一致。

例外是嵌套 lambda 内的赋值。前端把经嵌套传递的捕获视为不可变（`var x = 0; run({ run({ x = 2 }) })` 报 L0135），而外层的捕获收集会把它当作 mutating 捕获（Inout 操作数）。去掉闸门后，这一形态会被静默接受。

## 2. 范围

- 投影：`captures` 不再因为出现嵌套 lambda 而报告范围外，只记录嵌套 lambda 的区间。区间内的赋值报告范围外（`general: assignment in a nested lambda`），内层给自己的局部赋值也保守地归入这一类。
- 测试：`general_closure_captures::a_nested_lambda_is_projected_with_its_enclosing_body`（12 例），以及 `unproven_captures_stay_out_of_scope` 中的嵌套赋值两例（替换原来的嵌套 lambda 一例）。

### 复查补充（PR #903 期间）

SPEC-1013 的随机差分暴露了一个由本切片引入的 span-differs。外层 lambda 的捕获不可用时，前端不检查它的体，其中嵌套的 lambda 也不检查（SPEC-0990）。但合并判定只忽略区间包含失败位置的那个 lambda，嵌套 lambda 的体内拒绝仍被合并：

```
val t = y; run({ run({ eat(v) }); look(y) })
```

修复：`Projection::check` 先收集不查体的 lambda 的区间，区间内嵌套的 lambda 一并忽略。测试见 `general_lambda_bodies::a_lambda_with_an_unavailable_capture_is_not_checked` 的嵌套两例。

同时，PR #903 的物理行护栏指出 `kernel_projection/mod.rs` 超过 1000 行（998→1006）。合并判定（`impl Projection` 的 `single`/`check`）按职责移入新模块 `kernel_projection/verdict.rs`，`mod.rs` 降为 926 行。

## 3. 非目标

- 不改内核与前端。嵌套 lambda 内的赋值留待以后区分内层自身的局部与传递捕获。

## 4. 验收

- [x] 判定测试期望值逐例用 `kovenc check` 的前端诊断核对。未收窄时，嵌套赋值一例是静默丢失（实测）。
- [x] 全仓门禁零分歧；随机差分不新增失败，范围外减少。

## 5. 验证记录

| 验收项 / 命令 | 结果 | 说明 |
|---|---|---|
| `cargo test`（`scripts/loan_kernel/phase2_replay`） | 551 passed | — |
| `cargo test -p lang-frontend --lib ownership_checking` | 963 passed | — |
| `cargo test -p lang-cli --test ownership_shadow_cli` | 8 passed | — |
| `cargo clippy -p lang-frontend-kernel -p lang-frontend -p lang-cli --all-targets -D warnings`、`cargo fmt --check` | 通过 | 内核未改，未重跑内核测试 |
| 全仓门禁 `check_ownership_shadow.py --jobs 4` | functions=2274、agree=2263、out_of_scope=11、divergences=0 | — |
| 随机差分种子 0–5999 | failures=0；范围外 2676→2558，对照函数 2965→3083 | 新原因 `assignment in a nested lambda` 46 个；原嵌套 lambda 的其余部分转入其他 lambda 写入闸门 |
| 新上下文复审 | 70 个探针全部一致或范围外 | 两层与三层嵌套、并列 lambda、闭包局部与逃逸、move lambda、捕获来源、嵌套赋值闸门未被绕过 |
| 复查补充（嵌套不查体 + `verdict.rs` 拆分）：phase2_replay 552、frontend 963、shadow CLI 8、clippy/fmt、门禁 0 分歧、随机差分 0–5999 failures=0、尺寸护栏通过 | 通过 | 新上下文复审 20 个探针全部一致，move-aware 核对除修复外逐字一致 |

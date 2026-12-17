# SPEC-1020：所有权影子中 lambda 体内整值替换移动专属的 `var` 捕获

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：维护 lambda 捕获分类或体内捕获建槽时 · **唯一真源**：本切片的范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 2（所有权检查）；只改影子投影，不改内核与前端 |
| 语言规范 | 不改变 Guide |
| 批准依据 | 用户目标“继续推进 v2 内核开发” |
| 前置 Spec | [SPEC-1013](1013-ownership-shadow-captured-exclusive-borrows.md)、[SPEC-1019](1019-ownership-shadow-element-borrow-of-shared-capture.md) |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

lambda 体内直接赋值 `var` 捕获时，投影只对 Copyable 类型按 mutating 捕获处理；移动专属类型（`var x = Res(1); run({ x = Res(2) })`）的整个函数报告范围外（`general: lambda writes a captured place`）。前端接受这种整值替换，但不允许在体内移出该捕获（L0133），也不允许对它独占借用（L0135）：这与 Inout 形参的规则相同。

## 2. 范围

- `closure.rs::captures`：可变的自有局部在体内被直接赋值时，Copyable 与移动专属类型（PureMoveOnly、LexicalResource）都作为 mutating 捕获，外层按独占捕获处理。
- `lambda_body.rs::bind_capture`：移动专属的 mutating 捕获在体内建为 `Root::Exclusive` 槽，并登记为独占槽。体内移出它由既有的 `moves out of an inout parameter` 闸门报告范围外。
- 旧测试 `with_value_borrows_the_map_while_its_action_runs` 中给捕获的 `var` 重新赋值由范围外断言改为双方接受。

## 3. 非目标

- 体内移出这种捕获（前端 L0133）、对它独占借用（前端 L0135）、嵌套 lambda 中的赋值仍报告范围外。

## 4. 验收

- [x] 回放测试 `a_move_only_var_capture_is_replaced_in_the_body` 在撤掉改动时失败。
- [x] 全仓门禁零分歧；随机差分不新增失败。

## 5. 验证记录

| 验收项 / 命令 | 结果 | 说明 |
|---|---|---|
| `cargo test`（`scripts/loan_kernel/phase2_replay`） | 559 passed | — |
| `cargo test -p lang-frontend --lib ownership_checking` | 967 passed | — |
| `cargo test -p lang-cli --test ownership_shadow_cli` | 12 passed | — |
| clippy `-D warnings`、`cargo fmt --check`、`check_rust_sizes.py --base origin/main` | 通过 | — |
| 全仓门禁 `check_ownership_shadow.py --jobs 4` | functions=2320、agree=2308、out_of_scope=12、divergences=0 | — |
| 复审探测 22 例（先移出再捕获、与借用实参或借用局部冲突、`keep` 逃逸、体内移出或独占借用、循环、嵌套、替换后移出） | 无分歧 | 14 例一致，8 例为范围外 |
| 随机差分种子 0–5999 | failures=0；compared_f=4888、out_of_scope=582 | SPEC-1019 后为 compared_f=4748、out_of_scope=726；`lambda writes a captured place` 由 195 降为 0，原被它挡住的 8 个函数现报告 `lambda writes outside its body` |

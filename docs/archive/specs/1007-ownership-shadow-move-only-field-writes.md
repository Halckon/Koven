# SPEC-1007：所有权影子中移动专属字段的写入

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：维护内核 `Op::Write` 或投影的字段写入时 · **唯一真源**：本切片的范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 2（所有权检查）；放宽内核 `Op::Write` 的输入校验、右值被拒绝时跳过同一赋值的写入检查，投影移动专属一级字段的赋值；不改前端 |
| 语言规范 | 不改变 Guide |
| 批准依据 | 2026-12-14 用户同意门禁之后依次收敛范围外与已知内核更严、区间差异 |
| 前置 Spec | [SPEC-1006](1006-ownership-shadow-multi-block-loop-condition.md) |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

跟踪槽一级字段的赋值只投影 Copyable 字段；移动专属字段（`c.r = R(2)`）报告范围外（`general: writes a move-only field`），理由是“须回收旧值”。它是随机差分中最多的范围外原因：种子 0–1999 的 1358 个范围外里有 465 个，约 34%。

前端对这类写入的判定与 Copyable 字段相同：目标可写（L0134）、与持有中的借用局部不冲突（L0135）、根可用（L0131）。右值被移入字段（L0131/L0133 报在右值）。Koven 不允许单独移出移动专属分量（普通 class 与 value class 都报 L0132），字段因此不会单独不可用；旧值的回收不影响所有权判定。

## 2. 范围

- 内核 `graph::validate_write`：字段写入不再要求字段 Copyable；整值写入仍只用于 Copyable 根（移动专属根的赋值走 `ReplaceFresh`/`ReplaceFrom`）。`check_flow` 对 `Op::Write` 的判定不变。
- 投影 `write::write_field`：移动专属字段先处理右值——跟踪槽发 `Op::Move`（Borrow 形参由内核报 L0133），新值不发操作——再发 `Op::Write`。
- 内核 `visit_block`（复审发现）：前端在右值求值有诊断时不再检查赋值目标（`finish_assignment`），只报右值。同块中位于写入语句区间之内、先于写入的语句已被拒绝时，跳过这次 `Op::Write`（写入不改变状态）。原先内核两处都报、取区间最前的目标，Copyable 字段写入（`take(x); c.n = take(x)`，目标不可写）在本切片之前即为区间不同。
- 仍为范围外：右值是借用值（`general: stores a borrowed value into a field`）或借用局部；移动专属字段的右值跨块或形成 lambda（`general: move-only field write with a branching value`，复审发现：内核只在同块中识别右值的拒绝，右值与目标都出错时会区间不同）；调用实参求值之中的写入；多级字段。

## 3. 非目标与已知剩余

- 不建模旧值的析构顺序；所有权检查不依赖它。
- 不改前端。
- Copyable 字段写入的右值含分支或 lambda（`c.n = take(d.r) + (if (e) { 1 } else { 2 })`、`c.n = app({ take(x) })`）时，被拒的右值操作与写入不在同一块，右值与目标都出错时仍区间不同；本切片之前即如此，门禁与随机差分未出现。

## 4. 验收

- [x] 先写失败测试 `general_field_writes::a_move_only_field_write_consumes_its_value`（13 例：接受、L0134 两例、根不可用两例、右值移出三例、L0133、L0135），修复前报告范围外。期望位置逐例用 `kovenc check` 的前端诊断核对。
- [x] 内核测试 `field_writes::writes_are_well_formed` 改为：移动专属字段的写入有效并接受，整值写入移动专属根仍无效。
- [x] 复审发现：右值与目标都出错时内核先报目标（span-differs）。补失败测试 `general_field_writes::a_rejected_right_hand_side_skips_the_target_check`（Copyable 与移动专属字段、L0134 与 L0135 目标、L0131 与 L0133 右值），关闭内核规则时失败。
- [x] 全仓门禁零分歧；随机差分不新增失败，范围外减少。

## 5. 验证记录

| 验收项 / 命令 | 结果 | 说明 |
|---|---|---|
| `cargo test -p lang-frontend-kernel` | 227 passed | — |
| `cargo test`（`scripts/loan_kernel/phase2_replay`） | 549 passed | 修复前新测试报告范围外；关闭右值规则时右值优先测试失败 |
| `cargo test -p lang-frontend --lib ownership_checking` | 963 passed | — |
| `cargo test -p lang-cli --test ownership_shadow_cli` | 8 passed | — |
| `cargo clippy -p lang-frontend-kernel -p lang-frontend -p lang-cli --all-targets -D warnings`、`cargo fmt --check` | 通过 | — |
| 全仓门禁 `check_ownership_shadow.py --jobs 4` | files=789、functions=2274、agree=2262、out_of_scope=12、divergences=0 | 语料中没有移动专属字段写入的范围外 |
| 随机差分种子 0–5999 | failures=0；范围外 4068→3336，对照函数 1573→2305 | `writes a move-only field` 清零 |
| 新上下文复审（三轮） | 无静默丢失或内核更严；右值与目标都出错的次序差异已修（内核规则）；跨块右值对移动专属字段报范围外，Copyable 的同类旧差异记入第 3 节 | 90+20 个探针 |

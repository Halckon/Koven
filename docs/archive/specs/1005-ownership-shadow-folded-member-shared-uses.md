# SPEC-1005：所有权影子中经成员折算的保留根被后续操作数共享使用

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：维护通用投影的同调用保留时 · **唯一真源**：本切片的范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | Phase 2（所有权检查）；只改 `lang-frontend` 投影的范围外判定，不改内核与前端判定 |
| 语言规范 | 不改变 Guide |
| 批准依据 | 2026-12-14 用户同意门禁之后依次收敛范围外与已知内核更严、区间差异 |
| 前置 Spec | [SPEC-0975](0975-ownership-shadow-scope-batch1.md)、[SPEC-1004](1004-ownership-shadow-after-loop-state.md) |
| 前置 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 语言语义变更 | 否 |

## 1. Goal

同一调用中，经成员折算为整根共享保留的实参（多级字段链 `h.a.id`、枚举变体载荷 `e.op`），被后续操作数再次触及时，投影一律报告范围外（`general: operand touches a root reserved by the same call`）。整根保留比前端按字段判定粗：后续操作数移出或独占借用兄弟字段时会误判冲突。但只作共享使用时，整根共享保留与前端判定一致。全仓门禁中 `conformance/programs/expr_eval` 的 `eval`、`pending`（`combine(e.op, eval(e.left.value)?, …)`）因此留在范围外。

## 2. 范围

- 后续操作数触及经成员折算的保留根时，不再立即报告范围外：该根在本操作数求值期间记入 `Builder::shared_only`，照常以隐藏共享借用覆盖求值并投影。
- `push` 检查每条操作：对 `shared_only` 中的根，只有 Shared 实参、按值复制的字段实参与非独占借用算共享使用；移出、独占借用、写入、绑定、替换、逃逸与分量移出记为原有的范围外原因。
- `shared_only` 按调用帧截断：每个操作数开始与调用结束时恢复到调用入口长度，嵌套调用继承外层约束。
- 根本身的下标（`l[0]`，不入 `folded_at`）、Own/Inout 保留之后的触及、同一调用中的折算成员与独占字段并存，维持原有判定。

## 3. 非目标与已知剩余

- 不把整根保留细化为按字段保留；后续操作数对兄弟字段的移出或独占借用（前端按字段接受或另报）仍是范围外。
- 不改内核与前端。

## 4. 验收

- [x] 先写失败测试 `general_folded_reserve`：`later_shared_uses_of_a_folded_member_root_are_projected` 修复前报告范围外；`other_accesses_to_a_folded_member_root_stay_out_of_scope` 修复前后都是范围外。期望值逐例用 `kovenc check` 的前端诊断核对。
- [x] 全仓门禁零分歧，范围外减少 `expr_eval` 的 2 个函数；随机差分不新增失败。

## 5. 验证记录

| 验收项 / 命令 | 结果 | 说明 |
|---|---|---|
| `cargo test -p lang-frontend-kernel` | 227 passed | 1004+1005+1006 合流顶端，已合 main |
| `cargo test`（`scripts/loan_kernel/phase2_replay`） | 547 passed | 修复前新测试失败 |
| `cargo test -p lang-frontend --lib ownership_checking` | 963 passed | — |
| `cargo test -p lang-cli --test ownership_shadow_cli` | 8 passed | — |
| `cargo clippy -p lang-frontend-kernel -p lang-frontend -p lang-cli --all-targets -D warnings`、`cargo fmt --check` | 通过 | — |
| 全仓门禁 `check_ownership_shadow.py --jobs 4` | files=789、functions=2274、agree=2262、out_of_scope=12、divergences=0 | 单次 `kovenc check` 峰值 RSS ≤ 58 MB |
| 随机差分种子 0–5999 | failures=0 | — |
| 变异测试 | `touches_shared_only` 恒为 false 时负例失败 | — |
| 新上下文复审 | 无静默丢失或内核更严；按建议补绑定、替换、独占借用负例 | 写入在调用实参内另有闸门，不可达 |

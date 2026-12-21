# 离线所有权内核的形式化验证

> **性质**：非规范工程候选 · **状态**：未启用 · **读取时机**：补充所有权内核证明或有界穷举时 · **唯一真源**：本页维护 T1–T6 的验证目标、模型对应和验收边界

[离线内核](offline-kernel-development-plan.md)的算法已按 [ADR-0048](../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md)
迁入 [lang-frontend-kernel](../../crates/lang-frontend-kernel/src/lib.rs)。[离线差分包](../../scripts/loan_kernel/rust/Cargo.toml)
经路径依赖使用同一份实现。以下证据不改变 [Guide](../guide/README.md) 或前端判定权限。

## 目标与非目标

Lean 4 证明手写模型的性质，Rust 有界穷举直接调用真实内核。两者仍可能漂移。
本轮没有验证 Lean 与 Rust 的逐行等价、宿主投影、诊断位置、SSA、原生析构或运行时行为。
与 F6 的部分纯函数不同，本轮涉及 `Rc` 和动态集合，采用 Rust 测试，不引入 Kani 或新依赖。

## 模型与实现的对应

SPEC-1083 的 C01 审计以 `c073a0695` 为实现基线。下表给出原模型引入提交和 C02 后的证据。
Lean 包见 [模块清单](../../formal/v2_kernel/README.md)，Rust 相对路径从 `crates/lang-frontend-kernel/` 起算。
改变对应实现时，应复核模型前提并同步修订或标记失效。

| 性质 | Lean 模型及边界 | Rust 实现与有界对照 |
|---|---|---|
| T1 三值合流半格 | `kb1_drop_obligation`（`533933a5b`）的 `joinAvail` 满足交换、结合、幂等及两侧上界 | [merge_slots](../../crates/lang-frontend-kernel/src/ownership/slots.rs) 核对单槽 27 个三元组与四槽 6,561 对向量。四槽未穷举三元组 |
| T2 工作表终止 | `cfg_worklist_termination`（`76e842b9f`）的 `t2_worklist_termination_bound` 计双表入口更新，`t2_queue_transfer_bound` 计三表出队转移 | [flow_entries](../../crates/lang-frontend-kernel/src/graph.rs) 与 `ownership::merge` 的[计量测试](../../crates/lang-frontend-kernel/src/ownership/tests.rs)覆盖 128 个双表回边输入及 63 个持有表输入 |
| T3 接受路径安全 | `cfg_acyclic_soundness`（`76e842b9f`）证直线操作。`cfg_scoped_storage_soundness`（`14cf94c1b`）的 `t3_joined_path_sound` 证已检查路径在任意次等宽左右合流后，具体操作检查成功且返回时显式存储关闭 | [visit_block 与 check_storage](../../crates/lang-frontend-kernel/src/ownership.rs) 对照 [scoped_storage](../../crates/lang-frontend-kernel/tests/scoped_storage.rs) 及目标槽非空回归。未证任意 Rust CFG 都产生模型所需的已检查路径 |
| T4 赋值恢复需路径关联 | `cfg_acyclic_soundness` 的 `t4_recovery_needs_correlation` 证明仅凭合流后的源槽和目标槽，无法准确判定跨槽 `ReplaceFrom` 恢复后目标是否始终可用 | `checked_verdict` 与 `inspect_recovery` 的[互斥持有、两槽同空及恢复预算回归](../../crates/lang-frontend-kernel/tests/owned_slot_assignment.rs)。未证明恢复搜索算法完备 |
| T5 来源合流收敛 | `kb4_fixed_point`（`76e842b9f`）原有计数模型假设单调。`t5_merge_site_facts` 直接给出持有者与构造点并集及 `always_owned` 合取，`t5_map_merge_strict` 证明固定有限域中整表变化使势能严格递减 | [uniform::merge](../../crates/lang-frontend-kernel/src/cleanup/uniform.rs) 与 [Origins::merge_predecessor](../../crates/lang-frontend-kernel/src/cleanup/origins.rs) 的[合流测试](../../crates/lang-frontend-kernel/src/cleanup/origins/tests.rs)穷举 2 个持有者、3 个构造点的 50,625 对表，检查精确身份、变化标志、前驱快照和重复合流 |
| T6 标志计划与逐路径析构一致 | Rust 有界证据，未证明任意规模的析构计划 | [return_flags](../../crates/lang-frontend-kernel/src/cleanup/flags.rs) 与 [plan](../../crates/lang-frontend-kernel/src/cleanup.rs) 对照[独立路径枚举](../../crates/lang-frontend-kernel/tests/formal_bounded_exhaustive.rs)，另有显式寿命、跨槽和自赋值、有限循环回放 |

## 关键前提和反例

**T2 的计量范围。** B 为可达块数，S 为局部槽数，H 为借用局部数。每个块首次到达消耗一次更新，
随后值表、存储表和持有表的各槽至多从 `Empty` 或 `Present` 升为 `Maybe` 一次。根表固定。
每次入口变化最多入队一次，已有待处理项时不重复入队。出队一次消耗一次块转移，故总数至多
`B × (1 + 2S + H)`，无需转移单调。这个界只计入口传播，不含收敛后检查或赋值恢复重放。
H 为零时可用双表界。持有表测试中 B=14、S=1、H=3，三处借用都不立即关闭时，FIFO 实测
50 次转移，超过双表界 42。该输入结构合法，后续借用检查会拒绝。

**T3 的操作范围。** 双表模型限于结构已验证、无持有借用且由当前函数拥有的移动专属槽。
覆盖 `StorageLive`、`StorageDead`、`Init`、`Move`、`ReplaceFresh`、`ReplaceFrom`，
以及 `Transfer` 和 `BindOwn` 的成功移交。后者的词法及不可变性前置检查由 Rust 负责。
未覆盖失败恢复、复制、调用、字段冲突、持有借用、闭包捕获或 `MoveCapture` 诊断。
`cfg_loop_fixpoint_soundness`（`209714d44`）的 F-5 证明假定已给出循环后不动点，限于单值表。

**T4 的两组路径。** 源和目标“同时有值或同时为空”与“恰有一槽有值”都合流为两个 `Maybe`。
右值不可用时保留旧目标，所以前一组可能留下空目标，后一组总能保有值。

**T5 的固定域。** 每个持有者和每个静态构造点构成一个坐标。缺键与有键但不含该构造点分开，
缺键对应 `always_owned=false`。证明针对合流，块内移动或覆盖仍可删除旧来源。未证明容器实现或指针共享优化。

**T6 的穷举范围。** 取入口 0、按拓扑序编号的 1–6 块图，每块从后续块中取零至两个不同后继，
双后继取升序，允许不可达块。3 个词法资源槽按块号依次执行初始化 0、1、2，再用 0 覆盖 1，
随后用新值覆盖 2、0。较短图取前缀。独立枚举从 0 开始的递增子序列并逐边检查，核对计划没有
缺失或额外路径、返回动作的资源身份和逆序、标志模拟的覆盖位置与返回槽序列。
共 10,539 张图、22,223 条返回路径、14,102 次覆盖析构。未穷举操作排列或块号置换。
[另测](../../crates/lang-frontend-kernel/tests/all_return_traces.rs)同目标分支与 4096 个可达路径前缀的预算边界。

**C03 的源码对照。** [六份输入](../../scripts/loan_kernel/phase2_replay/tests/resource_trace.rs)覆盖直线、条件移出、提前退出、重新初始化、覆盖和循环。
[路径校验](../../scripts/loan_kernel/rust/tests/support/flow_paths.rs)按后继单独枚举返回路径，每块至多出现三次。
在这 12 条路径上，重放器逐次核对构造实例，标志解释器检查覆盖、作用域终止和返回时的析构。
删去一条中间路径或混入界外的合法路径都会失败。此对照限于词法资源和正常返回，未证明任意循环或宿主构图完备。

## 目录与 CI

[独立工作流](../../.github/workflows/v2-kernel-formal.yml)按路径触发，使用
[登记表](../../formal/v2_kernel/v2_lean_manifest.json)和[校验脚本](../../scripts/verify_v2_kernel_lean.py)
执行 Lean 4 v4.14.0 构建、警告和公理检查。T1–T6 可在仓库根目录定向复核。

```bash
python3 scripts/verify_v2_kernel_lean.py --filter cfg_
python3 scripts/verify_v2_kernel_lean.py --filter kb1_drop_obligation
python3 scripts/verify_v2_kernel_lean.py --filter kb4_fixed_point
cargo test --locked -p lang-frontend-kernel --lib -- t1_ t2_ t5_ either_arm_holding_the_destination_forbids_writing_at_the_join
cargo test --locked -p lang-frontend-kernel --test formal_bounded_exhaustive --test owned_slot_assignment --test scoped_storage --test all_return_traces
```

## 分阶段与验收

原 F-1（T1、T2）、F-3（T4、T5）和 F-4（T6）按上表范围复核。
F-2 的全部操作覆盖仍未达到，F-5 保留上述不动点假设。模型与实现间的未证明部分须继续用真实输入验证。
后续若调整判定权限，需按 ADR-0048 单独决策。

**C02 故障注入。** 在隔离副本中每次只改一个行为。下列六项均使原本通过的对应 Rust 测试失败。

| 编号 | 注入的错误 | 捕获错误的测试 |
|---|---|---|
| T1 | 将槽值不等才合流改成相等才合流 | `t1_merge_slots_semilattice_exhaustive_single_and_four_slots` |
| T2 | 从合流变化标志中漏掉 `held_changed` | `t2_held_slots_count_as_independent_worklist_updates` |
| T3 | 移除 `Transfer` 目标必须为空的检查 | `either_arm_holding_the_destination_forbids_writing_at_the_join` |
| T4 | 跳过联合路径恢复 | `exclusive_owners_keep_the_target_available_on_success_and_on_rhs_failure` |
| T5 | 将 `always_owned` 合取改为析取 | `t5_origin_merge_preserves_exact_sites_and_reports_every_change` |
| T6 | 跨槽赋值后把来源标志写成仍持有 | `t6_all_forward_dags_up_to_six_blocks_match_independent_paths` |

Lean 副本中把一次变化的入队量改为 2 时，`queue_pops_le_pot` 证明失败。
把来源合流的全路径持有改成任一路径持有时，`t5_merge_site_facts` 给出反例。
这些故障均未写入生产实现。

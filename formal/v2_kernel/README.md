# `formal/v2_kernel/` — v2 内核设计期小演算机证

> **性质**：非规范设计期形式化模型 · **工具链**：`leanprover/lean4:v4.14.0`（零 Mathlib） · **证据等级**：`proved (model, unbounded)`

本目录落实 [v2 内核形式化验证提案](../../docs/proposals/v2-kernel-formal-verification-plan.md) §2 / §4 与 [离线所有权内核形式化验证](../../docs/proposals/offline-kernel-formal-verification.md)（T1–T5 / F-5）的设计期小演算机证。所有模块保持零第三方依赖，不修改现行 Guide 规则，也不改变生产编译器路径。

## 模块清单（25 包 / 208 条无界模型级定理）

| 目录 | 模块 | 对应基底 / 性质 | 定理数 | 核心证明内容 |
|---|---|---|---:|---|
| `kb1_drop_obligation` | `V2Kb1DropObligation` | KB1 | 10 | 三值可用性半格、D10 裸指针屏障与存活借用屏障、单轨出口清理恰好一次/零双重释放、`open` 解除外层 `deinit` 并移交字段义务 |
| `kb2_kb3_loan_origin` | `V2Kb2Kb3LoanOrigin` | KB2 / KB3 | 10 | 任意深度 `Place` 路径重叠代数、K1 冲突矩阵单调性、Origin 并集上界与膨胀步、K3 可观察持有者保活 |
| `kb4_capability_derivation` | `V2Kb4CapabilityDerivation` | KB4 | 8 | 能力条件合取代数与单调性、任意长度结构体 `unsat` 不可伪造、`deinit` 阻断 `Copyable`/`EarlyDrop`、`borrow T` / `Arc<T>` / `Weak<T>` 跨能力公理 |
| `kb5_existential_abstraction` | `V2Kb5ExistentialAbstraction` | KB5 | 8 | `pack` 零隐式分配与能力位/析构表保持、X1 槽位与载荷覆盖判定、X2+X4 存在类型打开关闭 `swap`/`overwrite` 漏洞、`same` 模式保持与 K12 非对称细化 |
| `cfg_worklist_termination` | `V2CfgWorklistTermination` | T1 / T2 | 14 | 任意块数 `B` 与槽数 `S` 下工作表转移次数严格上界 `B * (1 + 2 * S)`（不依赖转移函数单调性） |
| `cfg_acyclic_soundness` | `V2CfgAcyclicSoundness` | T3 / T4 | 9 | 任意长度无环操作序列的抽象-具体相容保持与运行期检查可靠性（含 `init` 空槽前置条件，T3），以及 `ReplaceFrom` 逐槽合流不可分反例（T4） |
| `kb6_kb8_cell_suspend` | `V2Kb6Kb8CellSuspend` | KB6 / KB8 | 8 | `deinit`/同步函数禁挂起（S0）、K12 挂起细化、S6 挂起前必析构与 S2 帧保留三类判定、S5 并行全帧可转移、S7 帧销毁清单无漏、K19 内部可变流向门控 |
| `kb4_fixed_point` | `V2Kb4FixedPoint` | KB4 GFP / T5 | 9 | `D` 声明 × 7 能力 × 至多 `P` 个类型参数的泛型条件最大不动点 `7 * D * (1 + 7 * P)` 步终止上界，以及来源分析 `(holders, sites, alwaysOwned)` 单调势能严格递减（T5） |
| `u0_aliasing_failure_safety` | `V2U0AliasingFailureSafety` | U0 AL / FS | 10 | 异分配无别名、共享只读兼容、同分配非 `cell` 及 AL7.2 活动安全引用/守卫写冲突与不可变写禁止（AL1–AL7.2）；按 `failureCleanupOrder` 逐动作执行清理的零泄漏证明与 `deinit`/二次失败确定性中止（FS1–FS5） |
| `cfg_loop_fixpoint_soundness` | `V2CfgLoopFixpointSoundness` | F-5（带回边） | 12 | 任意迭代次数 `k : Nat` 下的循环后不动点不变量保持、全迭代具体检查可靠性（含 `init` 空槽前置条件），以及循环出口后续路径可靠性 |
| `kb3_origin_contract_refinement` | `V2Kb3OriginContractRefinement` | K6 / K12 / K16 / K20 | 9 | 局部存储不可逃逸（K6）、任意深度前缀覆盖传递性（K16）、签名列表级合同细化可靠性（K12），以及 `into v.origins` 签名拒绝（§82） |
| `kb2_two_phase_and_reborrow` | `V2Kb2TwoPhaseAndReborrow` | K4 / K21 | 8 | 两阶段借用预留期只读许可/写移独占禁止与激活期任意重叠借用冲突（K21），以及 K4 父持有者子借用暂停、死亡恢复与不相交豁免 |
| `kb1_partial_move_and_replace` | `V2Kb1PartialMoveAndReplace` | K23 / K24 / K26 | 8 | `deinit` 外禁部分移出、内可移出（K23/K24）；部分移出阻断整值使用并精确扣减剩余析构数（K8）；`replace` 要求 `empty` 且保持整值可用与析构数不变（K26） |
| `kb3_recursive_view_folding` | `V2Kb3RecursiveViewFolding` | K16（递归折叠） | 9 | 递归路径折叠幂等性、任意后缀有界深度折叠、保守前缀可靠性、递归边界覆盖任意深层访问，以及兄弟字段隔离与单调性 |
| `kb2_closure_capture_and_escape` | `V2Kb2ClosureCaptureAndEscape` | 闭包 / L0137 / C3 | 7 | 零捕获全能力、独占捕获禁 `Copyable`（K8）、任意借用捕获触发 `L0137` 禁逃逸（无视 `from`）、只读 `Shareable` 捕获满足作用域并行 `Transferable` |
| `cfg_scoped_storage_soundness` | `V2CfgScopedStorageSoundness` | 显式存储寿命双表 T3 | 9 | `storage` 与 `values` 双表相容保持、`StorageLive`/`StorageDead`/`Init`/`Move`/`ReplaceFresh` 全操作可靠性，以及 `Return` 边界无未关闭显式寿命槽 |
| `kb1_break_and_temporary_cleanup` | `V2Kb1BreakAndTemporaryCleanup` | §66 `break` / §68 临时值 | 5 | 动作驱动的循环 `break` 局部零泄漏且外层不变、移走后 `break` 出口合流为 `maybeMoved`，以及多实参表达式中途失败逆序零泄漏 |
| `kb2_od1_binding_slot_and_substmt` | `V2Kb2Od1BindingSlotAndSubstmt` | OD1 A1 / §81 语句内活性 | 7 | 禁止裸借用参数与局部借用变量显式取址（保留字段投影与 `Slot`）；语句内细粒度活性严格精化整句近似，同时保证 `pending`（含两阶段父借用）与 `deinit` 持有者恒存活 |
| `kb1_rc_weak_refcell_guard` | `V2Kb1RcWeakRefcellGuard` | §70 `Rc`/`Weak` / §71 `RefCell` | 8 | `Rc` 析构屏障与 `Weak` 零标志提前析构差异、两者均禁跨并行挂起；`RefCell` 共享/独占运行期守卫互斥不变量保持及守卫 `deinit` 精确还原 |
| `kb8_structured_scope_and_generator` | `V2Kb8StructuredScopeAndGenerator` | §25/§75 `Scope` / §79 生成器 | 7 | `Scope` 声明晚于来源即保证 LIFO 先析构（K9/K22）；`yield` 禁用于同步/`deinit` 且禁逃逸帧局部（S0/K6）；出借型生成器活跃期阻断推进与销毁 |
| `kb1_open_and_deinit_composition` | `V2Kb1OpenAndDeinitComposition` | §39–§59/§74 `open` 组合 | 5 | K24 禁 `deinit` 内 `open`、K25 禁 `cell`/容器而放行 `local` 具体接收者；混合拥有/直接借用字段仅对拥有字段建义务且动作驱动清理零泄漏 |
| `kb3_alias_path_live_lookup` | `V2Kb3AliasPathLiveLookup` | K20 单一账本与现查 | 7 | 唯一目标直接覆盖释放旧来源、多目标或 `flows` 保守并入、无关拥有者不污染、现查必见最新流入来源及调用方持有者保活 |
| `kb1_early_drop_compensation_and_failure_order` | `V2Kb1EarlyDropCompensationAndFailureOrder` | K18 补偿 / K22 顺序 | 6 | 不可观察值分支末零标志补偿析构与作用域末带标志析构的析构次数等价；`holder < source` 声明序在可失败 `flows` 调用点必拒 K22 |
| `kb4_kb5_generic_bounds_and_opening` | `V2Kb4Kb5GenericBoundsAndOpening` | CAP / C7 / §78 分流 | 6 | 默认类型参数上界与 `Rc<T>` 拒绝 `Ticket`/`Unforgettable` 而 `Box<T>` 放行；存在类型入 `inout T` 按 `slot` 单态化 vs `payload` 隐式打开分流 |
| `u0_ub_counterexamples_witness` | `V2U0UbCounterexamplesWitness` | U0 UB1–UB6 反例见证 | 9 | 悬垂读、越界、未对齐、可变别名写冲突、非 `Transferable` 跨线程与非 `Shareable` 跨线程共享读的最小反例见证与正例可靠性 |

## 本地与 CI 校验

```bash
python3 scripts/verify_v2_kernel_lean.py
```

脚本按 `formal/v2_kernel/v2_lean_manifest.json` 逐包执行 `lake build`、`lean -DwarningAsError=true` 与 `#print axioms` 校验，拒绝空列表、重复定理、未登记目录与非核心公理（仅允许 `propext`、`Quot.sound`、`Classical.choice`）。远端 CI 由 `.github/workflows/v2-kernel-formal.yml` 按路径触发执行。

# `formal/v2_kernel/` — v2 内核设计期小演算机证

> **性质**：非规范设计期形式化模型 · **工具链**：`leanprover/lean4:v4.14.0`（零 Mathlib） · **证据等级**：`proved (model, unbounded)`

本目录落实 [v2 内核形式化验证提案](../../docs/proposals/v2-kernel-formal-verification-plan.md) §2 的设计期小演算机证，对应 KB1–KB5 四组基底核心不变量。所有模块保持零第三方依赖，不修改现行 Guide 规则，也不改变生产编译器路径。

## 模块清单

| 目录 | 模块 | 对应基底 | 定理数 | 核心证明内容 |
|---|---|---|---|---|
| `kb1_drop_obligation` | `V2Kb1DropObligation` | KB1 | 10 | 三值可用性半格、D10 裸指针屏障与存活借用屏障、单轨出口清理恰好一次/零双重释放、`open` 解除外层 `deinit` 并移交字段义务 |
| `kb2_kb3_loan_origin` | `V2Kb2Kb3LoanOrigin` | KB2 / KB3 | 10 | 任意深度 `Place` 路径重叠代数（自反、对称、异根不相交、同层兄弟字段任意后缀不相交）、K1 冲突矩阵单调性、Origin 并集上界与膨胀步、K3 可观察持有者保活 |
| `kb4_capability_derivation` | `V2Kb4CapabilityDerivation` | KB4 | 8 | 能力条件合取代数与单调性、任意长度结构体 `unsat` 不可伪造、`deinit` 阻断 `Copyable`/`EarlyDrop`、`borrow T` / `Arc<T>` / `Weak<T>` 跨能力公理 |
| `kb5_existential_abstraction` | `V2Kb5ExistentialAbstraction` | KB5 | 8 | `pack` 零隐式分配与能力位/析构表保持、X1 槽位与载荷覆盖判定、X2+X4 存在类型打开关闭 `swap`/`overwrite` 漏洞、`same` 模式保持与 K12 非对称细化 |

## 本地校验命令

```bash
python3 scripts/verify_v2_kernel_lean.py
```

脚本按 `formal/v2_kernel/v2_lean_manifest.json` 逐包执行 `lake build`、`lean -DwarningAsError=true` 与 `#print axioms` 校验，拒绝空列表、重复定理、未登记目录与非核心公理（仅允许 `propext`、`Quot.sound`、`Classical.choice`）。

# IR0：所有权图规格前置草案、归因统计模板与多阶段路线图脚本设计

> **性质**：非规范候选设计（阶段一 IR0 前置草案） · **状态**：未启用（不修改 Guide，不取代 [ADR-0032](../adr/accepted/0032-ownership-refinement-layer.md)，不批准 Spec，不授权实现） · **读取时机**：在细化层迁移期间积累 IR0 归因数据、准备阶段一 IR0 正式规格与新 ADR，或扩展 `scripts/gen_roadmap.py` 支持多阶段路线图文件时 · **唯一真源**：本页维护 IR0 的归因统计模板、所有权图最小语句集/place 文法/不变量草案，以及多阶段路线图生成脚本设计；架构决断见[演进总纲之八](evolution-08-compiler-ir-escape-simd-selfhost.md) §2（J27–J30），实施排期见[之十三](evolution-13-implementation-roadmap.md) §4.2、§6、§7 第 5 项

[ADR-0048](../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) 已局部调整 J30 的启动时机，允许生产管线只读投影、影子对照。前端仍负责诊断与事实发布，细化层仍按 ADR-0032 消费事实。§1.4、§2.11 按 Guide v0.98 的主干快照复核，旧窗口与旧工件保留各自口径。本文不授权切换判定权、删除事实协议或改变阶段边界。

## 1. IR0 归因统计模板与降级门槛

按[演进总纲之八](evolution-08-compiler-ir-escape-simd-selfhost.md) §2.5，IR0 的第一步是**用真实修复历史检验“引入 frontend 所有权图”的必要性**，而非默认一定要建图。细化层迁移期间可按以下固定格式持续登记所有权检查与降低相关的 `fix(...)` 提交：

### 1.1 归因分类（主因互斥）

| 类别代码 | 归因类别 | 判定标准 | 预期能减少的返工 |
|---|---|---|---|
| **C1** | 同一规则两处实现不一致 | frontend 所有权检查与 codegen 降低/校验对同一控制流或所有权语义各自推导并出现分歧 | 重复推导语义（J28） |
| **C2** | 事实协议缺失、过宽或多余 | `MissingFact`、`InvalidModel`、或为跨层传递新构造事实而反复扩张协议字段 | 为交接同一事实追加字段或凭据（J28） |
| **C3** | 新语法/控制流构造未覆盖 | 同一语义需在 AST 所有权遍历与 lowering 两处分别补分派分支（如 `UnsupportedNode`） | 重复解释语法和控制流（J27） |
| **C4** | 局部算法或边界缺陷 | 单层内部逻辑错误（如错误码、Span、LLVM ABI 细节），与跨层协议及重复分派无关 | 未证明可减少 |

### 1.2 统计登记表模板与止损门槛

```text
样本区间：固定起止 SHA [base_sha..head_sha]，仅计入触及 lang-frontend/ownership_checking 或 lang-codegen/ssa 的 fix 提交
字段：提交 SHA | 主因(C1/C2/C3/C4) | 涉及语法家族 | 症状（MissingFact/InvalidModel/诊断偏差/codegen错） | 备注
```

**降级止损门槛（沿用之八 §2.5）**：统计窗口收口时，若 `C1 + C2 + C3` 合计占比低（无法证明跨层协议与按树分派是主要返工源），则 IR1–IR4 **降级为“仅参考检查器使用”**，不启动生产所有权检查器重写与新 ADR。

### 1.3 首轮真实主干采样实证（`92383a60..e428bc5d`，2026-11-28）

对 `origin/main` 最近 800 个提交（`92383a60..e428bc5d`，覆盖 PR #441 → PR #501 的 `SPEC-0341` / `E3` / `SPEC-0392` 细化与迁移窗口）筛选触及 `lang-frontend/src/ownership_checking` 或 `lang-codegen/src/ssa` 的真实 `fix(...)` 提交，共得 **56 条**样本（全部固化在 `scripts/tests/test_ir0_attribution_sampler.py` 的 `REAL_WINDOW_56_COMMITS`）：

| 统计口径 | 样本数 | C1（双处规则分歧） | C2（事实协议/门禁失配） | C3（AST/双路径重复分派） | C4（单层局部缺陷） | 图可消除占比（C1+C2+C3） | 止损判定（门槛 50%） |
|---|---:|---:|---:|---:|---:|---:|---|
| **逐条人工复核（按 `git show` 改动文件与主因）** | **56** | **7 (12.5%)** | **7 (12.5%)** | **22 (39.3%)** | **20 (35.7%)** | **64.3% (36/56)** | **`PROCEED_IR1_ADR`** |
| 路径感知升级版 `ir0_attribution_sampler.py` | 56 | 6 (10.7%) | 8 (14.3%) | 23 (41.1%) | 19 (33.9%) | **66.1% (37/56)** | **`PROCEED_IR1_ADR`** |
| 初版纯标题关键词启发式（已淘汰） | 56 | 14 (25.0%) | 0 (0.0%) | 0 (0.0%) | 42 (75.0%) | 25.0% (14/56) | 漏报（未识别路径特征） |

主要返工簇：
- **C3 最大返工源（39.3%，22/56）**：AST 括号组 `grouped` 穿透 5 条（`a951dc6c`、`5c140cbb`、`6964506c`、`c5ae9142`、`93d070d4`）；`refine/subset` 准入与 `unit_lower` 双路径分流 11 条（`2f162ddd`、`46b348c3`、`35c2f53f`、`6d203139`、`3f1e8974`、`6573c9f3`、`62ee41e5`、`96de2e58`、`7dc47f42`、`61bbb425`、`c26047e6`）；Elvis / nullable 控制流 / AST 递归栈帧 6 条（`182a0a00`、`90ebf74f`、`320b84df`、`59c269e1`、`823df340`、`51845889`）。
- **C1 + C2 贡献最大单次跨层修改体量（25.0%，14/56）**：C1 含 `1fa838ee`（251 文件）、`4cbaf35f`（145 文件）、`89e473a9`（68 文件）、`978a24f4`、`0078eb0c`、`dd3d2432`、`4b689170`；C2 含 `3bcd444a`（152 文件，`lowering_facts.rs` + `refine/` + `verify_ownership/`）、`92cb7fc4`（24 文件）、`71fe9558`、`36f088c7`、`d16d7613`、`b5262a0f`、`f00860fe`。

首轮跨过 50% 的候选评审线。表中“图可消除”是当时对修复类别的估计，尚未测得实际节省的返工量。

### 1.4 B01 主干复核与迁移收益边界

固定 `b0b372423afbbf7c5fccae4089d9d2f11d867823..c073a06954da56174d26c2ce40f44c3f9e2bc463`。沿主干第一父链回退 30 次取左端（#899 后至 #927），区间包含侧支共 219 笔，去掉合并后 144 笔。沿用[原采样器](../../scripts/loan_kernel/ir0_attribution_sampler.py)的提交前缀与路径筛选，取全部 25 笔。每笔按 `git show <SHA> -- crates/lang-frontend/src/ownership_checking crates/lang-codegen/src/ssa` 复核范围内的主要变化，混合提交只计一次。标题、文件路径和错误码只用于初筛。两侧一起支持一种新形态归 C3，只有两侧各自实现同一规则且结论相悖才归 C1。

| 提交 | 初筛 | 复核 | 范围 | 改动与判断依据 |
|---|---|---|---|---|
| `ebedabf8cb48` | C2 | C2 | 其他 | 受信 Borrow 接收者已有来源合同，`validate_declarations` 解除额外的 `borrow_return_origins` 凭据要求 |
| `3aef4b582e24` | C3 | C4 | 其他 | `swap` 字段接收者在 Refine 准入和构建中补独占投影及逆序结束，未见前端重复分派 |
| `dc9a27f5afac` | C1 | C3 | 其他 | 隐式 `this` 的借用转发同时补前端来源追踪、Refine 接收者分派和槽位，另补单返回块准入 |
| `ccca8892e37e` | C3 | C4 | 其他 | 范围内只有 `subset/range_borrow.rs` 的导入换行和空行 |
| `d2c5fc963006` | C3 | C4 | 其他 | 局部活动 Ok 的可复制字段与 Err 的 String 借用在 Refine 按已有 owner、place 凭据放行 |
| `93fa3526149a` | C1 | C3 | 其他 | `r?.prop` 同时补前端 Member 调用合同、来源判定及后端静态调用、空值分支 |
| `4826db422718` | C1 | C4 | 其他 | 条件值、值类字段、扩展属性清理逻辑移入子模块，未发现相悖判定 |
| `ae48a3bfc57d` | C1 | C2 | 其他 | `UnitPreflightFacts` 新增实验双来源标记供 R-loop 拒绝越界使用 |
| `5764ea3fba02` | C4 | C4 | 影子 | 代理类型在 `type_ids` 占位，避免错位和嵌套可变捕获误判 |
| `e858ed03a22d` | C4 | C4 | 影子 | 可变捕获整值替换投影到 Exclusive 槽 |
| `405724fff9b8` | C4 | C4 | 影子 | 下标独占实参用 `written_root` 找到共享捕获 |
| `b9078809df6d` | C4 | C4 | 影子 | 循环借用局部区分前端不支持与投影范围外 |
| `22d04c78e659` | C4 | C4 | 影子 | 用最内层 lambda 边界区分体内写入和写捕获 |
| `2f59f507d3e4` | C4 | C4 | 影子 | 捕获冲突时合并判定不取体内拒绝 |
| `fe2387f5e4cf` | C4 | C4 | 影子 | 深层字段写入折算前核对深层借用与可写性 |
| `4b4b7a2bb18b` | C4 | C4 | 影子 | 共享捕获的下标赋值找回写入根 |
| `ddaf3272d22e` | C4 | C4 | 影子 | 显式独占实参识别共享捕获的名称及字段根 |
| `edf3a3a09c92` | C4 | C4 | 影子 | 被跳过的 lambda 内层拒绝一同排除 |
| `c5c3637588fd` | C4 | C4 | 影子 | 循环捕获失败时区分首轮和回边的拒绝 |
| `167a391cb21b` | C4 | C4 | 影子 | 字段链赋值追到捕获根再判共享能力 |
| `f239c83698a8` | C4 | C4 | 影子 | 嵌套 lambda 进入捕获扫描，单列嵌套赋值限制 |
| `a379997c3068` | C4 | C4 | 影子 | 移除循环体内分量移出的整类拦截 |
| `85b4a5c0b8c1` | C4 | C4 | 影子 | 移动专属下标初值绕开普通借用局部路径 |
| `f50de13cd24d` | C4 | C4 | 影子 | 枚举接收者先查共享保留再判范围外 |
| `efcb9e80ce52` | C4 | C4 | 影子 | 允许移动专属字段写入，先投影右值移动再检查写入 |

| 分母 | C1 | C2 | C3 | C4 | C1–C3 占比 |
|---|---:|---:|---:|---:|---:|
| 路径和标题初筛 | 4 | 1 | 3 | 17 | 8/25（32%） |
| 全部逐笔复核 | 0 | 2 | 2 | 21 | 4/25（16%） |
| 排除仅影子投影与判定的 17 笔 | 0 | 2 | 2 | 4 | 4/8（50%） |

按 §1.2 的完整分母，本轮建议只推进参考检查器与离线对照。影子组在采样路径内只改 `kernel_projection/`，含配套的内核、测试和工具修改。排除该组刚好达到建议线，余下八笔中还有两笔格式化或拆文件，改判一笔就相差 12.5 个百分点。旧窗口曾把部分单层准入改动计入 C3，不能直接推断返工趋势。没有采用 `fix:` 或 `fix(…):` 前缀的修复也未统计。

可优先验证隐式接收者与安全成员能否只去糖一次。受信来源和实验交接仍须证明来源和资格，即使消除额外字段也要保留对应检查。样本按提交计数，未测开发工时、运行开销或迁移后净收益，不据此启动生产重写。

在有完整历史的仓库根运行下列核对。它检查漏记、重复、初筛及分组，复核主因仍须回溯改动。

```sh
python3 -B - <<'PY'
from collections import Counter
from pathlib import Path
import re, subprocess
from scripts.loan_kernel import ir0_attribution_sampler as sampler

log = subprocess.check_output(["git", "log", "--no-merges", "--format=COMMIT %H %s",
                               "--name-only", "b0b372423..c073a0695"], text=True)
records = sampler.parse_git_log_text(log)
fixes = [r for r in records if sampler.is_in_ir0_scope(r)]
doc = Path("docs/proposals/ir0-ownership-graph-draft.md").read_text(encoding="utf-8")
rows = re.findall(r"^\| `([a-f0-9]{12})` \| (C[1-4]) \| (C[1-4]) \| (影子|其他) \|", doc, re.M)
index = {sha: (auto, group) for sha, auto, _, group in rows}
assert len(records) == 144 and len(rows) == len(fixes) == len(index) == 25
for fix in fixes:
    paths = [p for p in fix.files if any(m in p for m in sampler.OWNERSHIP_PATH_MARKERS)]
    group = "影子" if all("/kernel_projection/" in p for p in paths) else "其他"
    assert index[fix.sha[:12]] == (sampler.classify_commit(fix).category, group)
print(sampler.summarize_attribution(records).counts)
print(Counter(c for _, _, c, _ in rows), Counter(c for _, _, c, g in rows if g == "其他"))
PY
```

### 1.5 第二轮无重叠主干复核（`c073a0695..d44eb19cd`，2026-12-21）

沿用 §1.4 的采样脚本与逐笔复核口径，固定无重叠新窗口 `c073a0695..d44eb19cd`（共 205 笔非合并提交），按[原采样器](../../scripts/loan_kernel/ir0_attribution_sampler.py)的提交前缀与路径筛出 **31 笔**样本（仅 2 笔为影子专用，29 笔为非影子生产修复）。逐笔核对前后端非测试源码改动：

- **跨层严格复核（沿用 §1.4 规则：仅两侧同改规则分歧归 C1、事实协议扩张归 C2、两侧同步补分派归 C3，单层 Refine 准入归 C4）**：
  - **C1（3 笔）**：`a800b0528321`（前端 `dataflow/liveness.rs` + Refine `container.rs`/`element_swap.rs`）、`fc5fa4fa5540`（前端 `drop_planner/field_read.rs` + Refine `safe_member.rs`）、`072b7844a19e`（前端 `drop_planner/call_loan_end.rs` + Refine `result_propagation.rs`/`subset/*`）。
  - **C2（2 笔）**：`02df4028246d`、`ae3906f0095d`（前端 `product.rs`/`receiver.rs`/`drop_planner` 与 Refine `single_receiver_facts.rs`/`direct_unwind.rs` 扩展传播退出点借用/接收者事实协议）。
  - **C3（1 笔）**：`a16590f8099e`（前端 `type_checking/.../nullable_when.rs` 与 Refine `nullable_when.rs`/`build/when.rs`/`subset/named_route/when.rs` 两侧同步扩展多分支 String 非空匹配）。
  - **C4（25 笔）**：含 2 笔影子专用（`30a0dee5c159`、`138a2b683a57`）、1 笔仅前端（`56311f12f4e7`）与 22 笔仅后端（`refine/` 或 `unit_plan/`）。
- **结构性发现（Refine 内部 AST 准入/构建重复分派）**：在 22 笔仅后端修复中，有 **17 笔**（`db9ecc324140`、`a40b19242b9b`、`793254d9daaa`、`18e7674f9604`、`c399bd29bdf0`、`6cec3a71d820`、`f6a93cebd35c`、`80784db49ef0`、`a6c313ee124c`、`8b7801217422`、`54ce085d7c66`、`e789e8005ae3`、`87f208f57903`、`c5aa0714f33b`、`005598fcb74b`、`03b066702e0e`、`2458a38f8c93`，占非影子样本 **58.6%**）集中在 `refine/subset/*`、`refine/elvis.rs` 与 `refine/box_value.rs` 的 AST 级准入与构建分派（初筛归 C3）。

| 统计口径（`c073a0695..d44eb19cd`，31 笔） | C1 | C2 | C3 | C4 | C1–C3 占比 |
|---|---:|---:|---:|---:|---:|
| 路径和标题初筛（`ir0_attribution_sampler.py`） | 5 | 0 | 18 | 8 | 23/31（74.2%） |
| 严格跨层逐笔复核（§1.4 口径，全部 31 笔） | 3 | 2 | 1 | 25 | 6/31（19.4%） |
| 严格跨层逐笔复核（排除 2 笔仅影子，29 笔） | 3 | 2 | 1 | 23 | 6/29（20.7%） |
| 含 Refine 内部 AST 准入/构建重复分派（§1.3 口径，排除 2 笔仅影子） | 3 | 2 | 18 | 6 | 23/29（79.3%） |

**M1 复核结论**：在严格跨层口径下，纯 FE+CG 同步返工占比为 **6/29（20.7%）**，仍低于 50% 评审线；但将 Refine 内部重复解析 AST 语法与控制流的 **17/29（58.6%）** 纳入后，总计达到 **23/29（79.3%）**。这表明仅做 Phase 3 诊断切换的短期净收益有限，v2 所有权图真正的工程收益重心在于 **R01–R04（让 Refine 直接消费已检查图以退役 `refine/subset` AST 准入分支）**；因此维持 ADR-0050 提案状态，先通过 K02 多错与公开清理事实影子对照收口阶段 A 证据，再评审 K01 与 R01 试点。

## 2. 所有权图（Ownership Graph）最小规格草案（J27）

本节定义位于 `lang-frontend` 逻辑边界的唯一中间表示。**硬约束（回应 ADR-0032）**：所有权图**严禁包含 SSA 值类型、寄存器/调用 ABI、指针 niche 或字节布局信息**；它只表达类型检查之后的控制流、place、所有权移动/借用/析构与源码来源映射。

### 2.1 函数图结构与多态策略

- **基本单元**：每个具名函数、方法、lambda thunk 与 `deinit` 体对应一张 `OwnershipGraph`。
- **泛型多态（回应之八 §2.5 风险项）**：所有权图在泛型层面**保持多态**（一份图服务该泛型的全部实例化），节点上的能力谓词（`Copyable`、`Escapable`、`DropPolicy`、`Transferable`、`Shareable`）以**符号约束/占位谓词**保留，在具体单态化或[J46 接口产物](compilation-unit-dependency-rules.md)跨单元实例化时代入求值。这样既避免编译时间膨胀，也为阶段二 IR4 之后将 J46 泛型导出体从源码切至所有权图奠定基础。
- **输入资格与产物身份（对齐 J28 / J29）**：只有通过 Phase 2 完整类型检查、无 `Error`/`Deferred` 残留的函数体才允许构建 `OwnershipGraph`；带错误恢复的函数体显式标记为 `GraphStatus::Poisoned`，禁止进入 IR3 权威检查或 IR4 细化层消费。

### 2.2 Place 文法

```ebnf
place      = local_root, { projection } ;
local_root = LocalId ;                     (* 参数、this、局部 val/var、显式物化临时槽 *)
projection = ".field(", FieldId, ")"       (* class / value class 字段投影 *)
           | ".variant(", EnumCaseId, ", ", FieldId, ")"  (* smart-cast 后枚举变体载荷 *)
           | ".index(", Operand, ")"       (* 容器元素 place，仅用于借用/读写，不隐式部分移出 *)
           | ".deref" ;                    (* 借用引用 / Box 解引用投影 *)
```

- 每个 `LocalId` 记录：声明类型（Phase 2 `TypeId`）、可变性（`Val` / `Var`）、模式（`Own` / `Borrow` / `Inout`）、词法作用域 `ScopeId`、以及是否属于用户源码绑定或去糖临时槽。
- **不引入显式生命周期参数**：`LoanId` 与 `Origin` 直接由图上数据流（[借用内核演算](loan-kernel-calculus.md) §2）推导，不进入类型语法。

### 2.3 语句集与控制流终结符

**基本块内语句（`GraphStmt`）**：

| 语句 | 语义 | 消费者 |
|---|---|---|
| `StorageLive(local)` / `StorageDead(local)` | 标记局部槽位的词法存活起止边界 | L0/L1 活性分析、IR2 析构展开 |
| `Init(place, rvalue)` / `Assign(place, rvalue)` | 首次初始化或覆盖赋值（覆盖前须先处理旧值析构） | 借用检查、IR2、IR4 |
| `Move(place)` / `Copy(place)` | 显式区分所有权移出与 `Copyable` 复制（由 C0 能力谓词决定） | 借用检查、IR4 |
| `Transfer(source, destination)` | 在同一节点消费源处的整值并初始化目标槽，沿控制流保留资源身份 | L0、IR2 清理义务 |
| `LoanBegin(loan, kind, place, parent?)` | 建立 `Shared` / `Exclusive`（含 `Reserved` 两阶段预留状态）或子 loan | L0/L1 借用检查、IR4 |
| `LoanActivate(loan)` | **两阶段借用激活点**：置于所有实参求值完成、进入被调方之前，把 `Reserved` 接收者借用升级为 `Active` 并在该程序点重新校验仍存活的重叠借用（区分实参期已结束的临时读与持续到调用边界的共享借用，对齐 Guide 10） | L0/L1 借用检查、IR4 |
| `LoanEnd(loan)` | 结束指定 loan（IR1 影子版按词法/现行规则放置，L1 改为活性分析产出） | L0/L1、IR4 |
| `LoanUse(loan)` | 标记借用结果的使用，以便核对该 loan 在每条可达入边仍有效 | 离线 L0 来源验证 |
| `Drop(place, policy, condition)` | IR2 析构展开遍插入的显式析构动作：**策略与执行条件正交**——`policy ∈ { Immediate, LexicalRequired }`，`condition ∈ { Unconditional, Conditional(DropFlagId) }`（支持带 `deinit` 的值仅在单分支被移动时，汇合处同时满足 `LexicalRequired` 与 `Conditional(flag)`） | IR2/C1、IR4 |
| `SuspendPoint(id, live_set)` | **阶段五 KB8 预留槽位**：标识 `yield` / `suspend` 挂起边界，阶段一–四不产生 | IR5（S3/S4） |

**基本块终结符（`GraphTerminator`）**：

| 终结符 | 语义 | 说明 |
|---|---|---|
| `Goto(target)` | 无条件跳转 | 普通控制流 |
| `Branch(cond, then_bb, else_bb)` / `Switch(discriminant, arms, default?)` | 条件与枚举判别跳转 | 覆盖 `if`、`when`、`while`、`&&`/`||` |
| `Call(callee, args, dest, normal_bb, failure_bb?)` | 函数/方法/闭包调用；**预留 `failure_bb` 失败出口边** | **落实 [FD0](fd0-supervision-boundary-litmus.md) 预留 #3**：阶段一 `failure_bb` 置空（v1 abort 直接终止进程），阶段四 FD1 启用显式监督边界时激活为失败展开路径 |
| `CheckedOp(op, operands, dest, normal_bb, failure_bb?)` / `Fail(reason, failure_bb?)` | **可路由的本地程序失败**（越界检查、整数溢出、`!!`、`error()`） | 与 `FatalAbort` 严格分离：阶段一 `failure_bb = None`（进程直接 abort）；FD1 启用监督边界后将本地检查接入 `failure_bb = Some(cleanup_bb)`，沿当前函数展开至最近监督边界 |
| `Return` | 函数正常返回（含 `?` 提前返回，均走普通 `Return` 而非 `failure_bb`） | 与 Guide 09 一致 |
| `FatalAbort(reason)` | **不可路由的致命进程终止**（`deinit` 失败、失败跨越 FFI 帧、runtime 内部错误），永无后继块 | 任何版本均直接终止进程且不执行待运行析构（对齐 U0 FS6/FS7/FFI5） |

### 2.4 源码映射与诊断保真（回应之八 §2.5 风险项）

每条 `GraphStmt` 与 `GraphTerminator` 必须携带不可变元信息：

- `span: Span`：精确指向原 AST 表达式/声明的 UTF-8 字节半开区间；
- `desugar_origin: DesugarOrigin`（封闭枚举：`Direct`、`PostfixQuestion`、`ForIteration`、`TwoPhaseReceiver`、`ShortCircuit`、`CompoundAssign`、`ImplicitDrop`、`ClosureCapture`）。

诊断渲染器按 `desugar_origin` 选择面向用户源码语法的模板（例如 `PostfixQuestion` 报“`?` 传播路径上……”而非暴露内部临时槽名），避免图检查导致诊断质量回退。

### 2.5 分层校验与影子差分门槛（J28 / J29）

构图结构校验与 Phase 3 所有权诊断必须严格分层，避免把本应由 Phase 3 诊断的用户源码错误误判为内部图损坏：

1. **构图结构校验（IR1 构图后立即执行，只检图本身完好性）**：
   - CFG 可达块均以合法终结符结尾，无悬空 `BlockId`、`LocalId`、`LoanId` 或跨作用域非法引用；
   - 每条语句与终结符均携带合法 `Span` 与 `DesugarOrigin`；
   - `LoanBegin` / `LoanActivate` / `LoanEnd` 的 `LoanId` 引用闭合且 `parent` 引用合法；
   - **不在此层拒绝**“移动后再次使用”“未初始化读取”“借用冲突”等用户源码所有权错误——这些合法构图后的程序必须交给 Phase 3 图上检查器产出稳定错误码与主 `Span`。
2. **Phase 3 图上所有权分析与 IR2 展开后不变量**：
   - 图上检查器负责对 `Move`/`Copy`/`Init`/`LoanBegin`/`LoanActivate`/`LoanEnd` 执行流分析，在冲突点或二次使用点报告与生产检查器一致的诊断码与主 `Span`；
   - 对**已通过 Phase 3 检查**并完成 IR2 析构展开的合法图，额外校验：每条正常返回与可路由失败出口路径上，每个 `MoveOnly` 资源恰好被消费或析构一次（零漏析构、零双析构）。
3. **IR1–IR3 影子切换门槛**：
   - 在已声明支持的语法切片内，图参考检查器与生产检查器在全部测试语料（含正例与应拒绝反例）上比较接受/拒绝、诊断码与主 `Span`；
   - 任何差异必须归因到“生产实现缺陷 / 构图器缺陷 / 规格模糊 / 已批准语义放宽”四类之一。离线差分门要求预先声明非空语料范围，两端都有结果，且所有已观察差异都有适用于该用例的批准引用。缺报、额外用例和未修复的已归因差异都会阻止通过；
   - 必须包含手工故障注入测试（故意在已检查图中构造悬垂 loan、双析构或错调用目标），确认展开后不变量与跨阶段差分均能稳定拦截。

**离线原型验证（2026-11-28）**：
- **归因统计与止损门槛（P0-2）**：`scripts/loan_kernel/ir0_attribution_sampler.py` 与 `scripts/tests/test_ir0_attribution_sampler.py`（4 组单测），结合路径特征（`lowering_facts.rs`、`refine/subset/`、`provider/borrow_result.rs` 等）与标题关键词互斥归入 C1–C4，过滤仅测试侧修改误判，并在真实主干 56 条样本（`92383a60..e428bc5d`）上复核通过。
- **IR0 两层校验、故障注入与影子差分门槛**：`scripts/loan_kernel/ir0_graph.py` 与 `scripts/tests/test_ir0_graph.py` 覆盖 `Poisoned` / 悬空引用 / 非法 `Span` / `FatalAbort`、用户二次移动分层、`LexicalRequired` + `Conditional(DropFlagId)` 正交组合、`Call.failure_bb` vs `FatalAbort`、`LoanActivate` 两阶段激活冲突与 `evaluate_shadow_diff`。后者的 `passes_differential_gate` 只给出本次差分结论。J30、批准引用与实际差异的对应审查、析构和下游证据仍各自验收。
- **IR2 接收者预留期**：对[三份已有接收者语料](../../scripts/loan_kernel/ir1_receiver_calls.py)的中立图，在正常返回时为仍存活的 worker 补入显式 Drop。[重放测试](../../scripts/tests/test_ir1_receiver_calls.py)验证临时共享读正常结束、持续共享借用在激活处冲突、实参移走接收者时报告 `MOVE_WHILE_BORROWED`。三份固定 `kovenc check` 工件各自接受第一例，后两例在原有源码位置报 L0135。IR2 检查图上的冲突种类；形参求值顺序和源码位置取证沿用 IR1 对照。
- **同签名调用目标错换**。单文件 Phase 2 清理宿主从已验证的调用表中，按函数体和表达式字节区间收集直接源码调用的声明身份，沿候选入口分别重放条件真假两条路径，核对直接调用相对于条件的位置、顺序、目标声明、Own 形参及根操作数。将两个 `own Resource → Unit` 函数的目标互换时，图结构及整值所有权仍可通过，声明核验拒绝错图。直接修改源码以互换调用后，新快照接受新的目标绑定。原提交 `f7f62110` 记录：三份已核实身份的固定编译器均静默通过两份源码的静态检查，用 `kovenc run` 执行均输出 9 行（迁移时未重跑，差异样例也未附 `.stdout`）。首行为 `branch`，随后两次调用各输出 `left, first, right, second`；只交换目标的源码各输出 `right, first, left, second`（每项一行）。此切片验证单个宿主内的源码声明调用。内联的工厂体调用随每次入场重复出现，按 Phase 2 调用表核对目标、形参和实参槽，并须恰好一次落在同块 `BindOwn` 与形参 `StorageDead` 之间；单独删除、重复、挪到假路径或入场之前的内联调用均被拒绝；入场窗口本身的个数与所在路径不与源码中的工厂调用点绑定，本切片不核对。它们不参与直接调用的路径顺序。嵌套词法域（scoped）投影不经过这项核对。内建打印与其他资源语句之间的次序、跨 Unit、泛型实例及 ABI 调用仍需单独取证。[正反例](../../scripts/loan_kernel/phase2_replay/tests/source_cleanup/call_targets.rs) · [原生样例](../../scripts/loan_kernel/differential_cases/cleanup-call-targets.ko)
- **整值析构计划对照（P0-1）**：`scripts/loan_kernel/ir1_ir2_lowering.py` 从 `checker.py` 已接受且受支持的函数取得旧析构计划，并构造 `OwnershipGraph`。图的 IR2 校验首先检查结构，再与 `DP.Verifier` 的析构校验结论对照。测试包含移除 `failure_bb` 与析构条件的故障注入。证据范围限于旧计划的整值投影。部分移出、用户拒绝、源区间保真及独立 Loan/Origin 分析仍需单独验收。

2026-11-30 在 `5d979638` 基线的离线切片中重放 `cases/*.lk`。`early_drop` 开、关两模式各扫描 111 个文件，每种模式各得到 1013 条 checker 函数产物记录。上游筛除 516 条，整值投影不支持 92 条，进入对照的 405 条均通过两套校验。这里以 checker 已登记的函数产物为分母，类型或签名阶段尚未生成记录的输入不计作函数对照。

### 2.6 独立影子验证的输入与准入

- 构图输入候选为完成 Phase 2 的同轮类型化 Unit，允许共享已选调用目标、类型、源码身份与语法糖映射。原型后续需从构图输入排除旧 checker 的诊断、Loan 事件、Origin 与析构计划。所有权有误但类型前置条件成立的程序也应进入结构校验及图上分析。
- 首轮用真实 `.ko` 的公开 `kovenc check` 与 `.lk` 的演算检查器对照，按 [Guide](../guide/README.md)先登记预期。可从仓库根目录运行 `python3 -m scripts.loan_kernel.kernel_differential --compiler <kovenc>`，固定构建要求见 [运行器说明](../../scripts/loan_kernel/kernel_differential.py)。工具和范围外诊断在报告中有独立结果。该对照覆盖局部整值转移正例、移动后使用拒绝及主诊断锚点。后续独立图实现以同一语料接入。
- IR3 的迁移证据包含选定切片的独立所有权分析、独立析构展开、诊断与下游等价对照、故障注入及双宿主结果。按 [J30](evolution-08-compiler-ir-escape-simd-selfhost.md#24-决断)和[实施路线](evolution-13-implementation-roadmap.md)先核准入，按新 ADR 对应切片审批权威切换。

2026-11-30 本地在 macOS arm64 用 Rust 1.96.0、LLVM 21.1.8 从 `5d979638` 重建 `kovenc`。两例接受／拒绝均与 Guide 预期相符，移动后使用的主诊断一例也匹配。`kovenc` 以 `L0131` 指向 `.ko` 第 6 行的 `original`，原型在对应 `.lk` 行报告 `K8`。二进制 SHA-256 为 `4b90709355ec458a0170c1c067f02a3bad9cbd3e10136fabc13c0755707dbe52`。

A06 的 [独立构图器](../../scripts/loan_kernel/ir1_straight_line.py) 直接消费共享 Parser 的语法产物。切片覆盖无参数同步函数中的 `.lk` 整值移动、`if (*)` 分支与合流、无 `break` 的 `while (*)` 回边以及移动返回，并保留操作的 UTF-8 字节区间。[整值所有权分析](../../scripts/loan_kernel/ir1_ownership.py) 从图上的 `Init` 和 `Move` 独立计算可用性。所有可达前驱都须保有被移动的值，包含不动点收敛后的循环回边。作用域标记用于校验局部存储状态，析构规划与真实类型化 Unit 接入另行验收。

差分运行器同时记录固定 `kovenc check`、参考 checker 和独立图分析的结果。分支和循环语料将 `.ko` 的布尔参数与 `.lk` 的不定条件对应。分支对照搬走无关 owner 与只在一臂搬走返回值，循环对照每轮建立新 owner 与反复移动外层 owner。负例按语料显式映射 `L0131`、`K8` 与图上的 `MOVE_UNAVAILABLE`。运行器核对三个结果与规则预期，并验证主诊断锚点分别落在合流后的移动和循环体内的移动。生产 E2/E3/E5 的 Unit 迁移、Refine 与分层复审范围见 [v1 路线图](../roadmap/by-stage.md#p1-结构)。

同一编译器基线上，加入图分析及控制流语料后的本地对照共执行六组正反例，三方判定 6/6，拒绝锚点 3/3。本轮文件与已核对的 E2、E3 分支及 E5 PR #515 无交集。

同一基线的后续借用切片覆盖直接 `trusted Unit` 调用中的整值和单层 `Int` 字段共享借用。构图由声明解析字段身份及参数类型，按源码顺序启用 `LoanBegin` 和后续移动，并经 `Call` 正常返回边发布 `LoanEnd`。独立分析以可达路径上的活跃 loan 检查 Place 重叠。整值借用和字段借用各有一对语料，分别验证同次调用移动另一 owner 且返回后再移动原 owner，以及较晚实参试图移动仍被借用的 owner。负例中固定 `kovenc check` 报 `L0135`，参考 checker 报 `K1`，图报 `LOAN_CONFLICT`。参考 checker 对照规则和源码行，固定编译器与图分别核对冲突操作及借用起点的字节区间。图层另有共享字段与整值独占的重叠对照。多层及独占投影、重借、两阶段独占、失败调用边和返回借用仍在本切片外。

加入单层字段后，以同一个固定 `kovenc` 二进制重放十个用例，三方判定 10/10，拒绝锚点 5/5。字段负例中的独立图从 `&original.id` 建立共享 loan，在后续 `move original` 处拒绝。编译器原生标签指向相应的 `original.id`。

后续离线图显式区分 `Transfer(source, destination)`、构造 `Init` 和外部消费 `Move`。在无环切片中，[独立清理核对器](../../scripts/loan_kernel/ir1_cleanup.py) 以可达块键与 `Init` 序号识别资源，并记录 `StorageDead` 和普通返回边界的计划。真实分支语料中，同一资源在真臂由 `moved` 清理，在假臂由 `unrelated` 清理，直接返回转移后的整值则无本地清理义务。旧计划的外部对照在真臂列出 `drop moved`，返回处以 `if_owned` 保护 `drop unrelated`。新图与义务生成可在禁用旧 checker 和析构校验器时运行，并能识别漏清理、双清理与错误 owner。该切片验收资源归属与次数，精确 ASAP 时机、失败路径、部分移出及循环动态身份留待后续。

两出口的[整值早退测试](../../scripts/tests/test_ir1_cleanup.py)让提前返回通过作用域内的目标槽移出原资源，正常返回移出另一个资源。每条路径仅清理本地剩余资源。把动作挪到另一出口或交换两个出口的动作分别触发缺失或错 owner。固定 `kovenc run` 执行[独立源码对照](../../scripts/loan_kernel/differential_cases/cleanup-early-and-normal-return.ko)，两条路径都先由被调方析构未移出资源，再由调用方观察并析构返回资源。离线 `.lk` 解析器尚缺臂内 `return`，图证据来自中立语料，旧参考演算未为该例产出析构计划。

[整值独占调用探针](../../scripts/loan_kernel/ir1_exclusive_calls.py) 从独立语料接收局部 `Var`/`Val` 与已经选定的实参模式，公开 `.ko` 文字只用于实际编译和源码位置核对。固定 `kovenc` 与独立图匹配三例：`Var` 独占加不同根共享时通过，`Val` 独占在 `&` 处报 `L0134`，同根独占与共享冲突时报 `L0135`。该对照单列两方结果，参考演算的分母保持原来的语料范围。

独立 L0 另用[直接构造的图](../../scripts/tests/test_ir1_reborrow.py)验证单层整值重借。父独占 loan 在所有可达前驱都须有效，才可授予同根的子 Shared 或 Exclusive 权限。子借用的冲突检查仅跳过授予它权限的父 loan，仍检查活跃兄弟。父先结束或父子根不同归错图。`Inout` 重借的返回延续与真实类型化 Unit 的重借输入另行验收。

共享父借用可继续授予同根的单层 Shared。即使调用者的原槽为 `var`，从 Shared 父借用请求 Exclusive 仍报 `LOAN_IMMUTABLE`。[原生对照语料](../../scripts/loan_kernel/differential_cases/shared-parent-reborrow.ko)从同一父借用读取两次，两个固定编译器均输出两次 `original`，接着输出 `done` 和析构的 `original`。把第一次读取改成 `edit(&held)`，两者均在 `&` 报 L0134，两个标签分别指向 `held` 的声明和选中的 `inout` 形参。再将父形参及调用实参改为独占，替换成功，输出顺序为 `original → replacement → done → replacement`。运行 `python3 -m scripts.tests.test_ir1_reborrow --compiler <kovenc>` 可重放三例。该整值基线另有以下一级字段扩展。

[普通字段重借差分](../../scripts/loan_kernel/ir1_projected_reborrow.py)固定于 `169f1dd7eb508dc395c893b0435cfa40b3aa4053`，运行 `python3 -m scripts.loan_kernel.ir1_projected_reborrow --compiler /path/to/kovenc`。宿主给出按普通 class 类型索引的字段声明，图在整值父 loan 的权限内比较子字段路径。两份固定 v1 工件各匹配四例。同次调用可借读 `left` 并借写 `right`；两次访问同一字段报 L0135，只读父借用或只读字段报 L0134。三个拒例均核对编译器主位置和两个标签。变换父权限、两个字段的可写性、两个子借用的权限及第二次借用的字段，64 份源码在每份编译器上均为 21 份接受、43 份拒绝，拒例首个错误码与图一致。类型与字段来自手工见证，多级重借与真实类型化 Unit 仍待验。

两份固定工件对该正例分别执行 `kovenc run`，均退出 2，stdout 为空，原生 lowering 报 `UnsupportedNode`。目前只能重放静态借用结论。

[整值接收者探针](../../scripts/loan_kernel/ir1_receiver_calls.py)对照固定 `kovenc` 与独立图。接收者先取得独占准入并保留权限，实参期间结束的临时共享读允许激活，持续到激活的共享实参和求值期间的整值移动均被拒绝。三例判定一致，两条拒绝均核对冲突实参与接收者的字节区间。另有固定编译器对照和图测试确认，保留前已存在的同根共享 loan 会在创建保留时阻止接收者取得权限。探针限整值可变接收者和普通返回。

[单来源借用返回探针](../../scripts/loan_kernel/ir1_borrow_returns.py)把声明来源、实际返回 Place 与已解析的形参到 loan 映射分别给图。被调方逐条检查可达正常返回。调用方在唯一正常边延续已选实参、建立子 loan 并结束无关实参，最后使用后依次结束子 loan 与来源 loan。固定 `kovenc` 与图在五例中判定一致，三条拒绝同时核对主次锚点。错绑子 loan、漏列参数、延迟结束无关实参或过早结束结果均归错图。当前范围是直接 `Borrow` 参数或其一层字段，以及每臂直接返回的分支。中立语料提供已解析的调用和形参身份，真实类型化 Unit、包装转发和 `Inout` 来源另行取证；旧析构验证和挂起帧布局显式拒绝此类图。

[caller 分支探针](../../scripts/loan_kernel/ir1_caller_branches.py)单独核对返回借用在两臂与合流处的用途。运行 `python3 -m scripts.loan_kernel.ir1_caller_branches --compiler <kovenc>`。中立图由宿主提供已选来源和显式结束点；固定的两份编译器各与图匹配四例。

| caller 控制流 | 固定编译器的静态观测 |
|---|---|
| 在一臂建立并使用绑定，另一臂消费来源 | 接受 |
| 分支前建立绑定，一臂使用，另一臂消费来源 | L0135，主区间 `505..511` |
| 分支前建立绑定，两臂均使用，合流后消费来源 | L0135，主区间 `529..535` |
| 一臂消费来源，合流后继续使用绑定 | L0135，主区间 `470..476` |

三个拒例都核对选定实参 `423..429` 及消费形参 `43..56`。中间两例体现固定版本在缺少精细结束点时的保守行为。[回归](../../scripts/tests/test_ir1_borrow_returns.py)为两臂分别提供最后一次使用完成后的结束点时，图接受合流消费；若只在消费臂提前结束而合流处仍要读，图报 `invalid-graph`。原样运行通过静态检查的臂内绑定例时，两份编译器都报告原生 `UnsupportedNode`；仅将消费函数中的 `println(h.name)` 改为 `println("taken")`，两者均依次输出 `borrowed` 和 `taken`。

### 2.7 A02/A03 定向规则映射与 A07/A08 差分账本

| 复审项 | 现行规则与本次证据 | 边界与待验风险 |
|---|---|---|
| 调用期 loan 与合流 | 按实参源码顺序建立借用。同次调用后续实参移动被借用的根触发冲突，普通返回后可再次移动。图合流时，任一可达前驱上的活跃 loan 都参与冲突判断，公共 `LoanEnd` 在全部可达前驱上验证。见 [调用期 Loan](../guide/10-ownership-borrowing-drop.md#所有者参数绑定与调用期-loan)与[图上 loan 回归](../../scripts/tests/test_ir1_loans.py)。 | 当前 `.lk` 构图覆盖声明明确的直接同步调用及正常返回边。单来源借用返回已有中立图两方对照，真实类型化 Unit 的参数绑定仍待取证。 |
| 存储生命周期 | CFG 在 `StorageDead` 前结束该存储上的全部 loan，正常返回无遗留活跃借用。缺失的结束标记归错图，用户移动冲突保留为语义拒绝。见 [L0 存储校验](../../scripts/loan_kernel/ir1_ownership.py)。 | 图上存储结束的形状证据和 IR2 的析构义务分开验证。当前结果仅覆盖可达块。 |
| Place 重叠与类型能力 | `Place` 根与一层普通字段采用前缀重叠。共享字段与整根移动冲突，另一根的移动通过。字段身份及参数类型先由离线构图器查声明。语料中的普通 `class` 按 `MoveOnly` 对照。见 [Place 规则](../guide/10-ownership-borrowing-drop.md#place-重叠与冲突矩阵)与 [Copyable 判定](../guide/11-copyability-layout-construction.md#封闭的-copyable-判定)。 | 生产 Place 需要已解析的稳定根和投影身份。索引、超出一级普通字段的投影重借、多层字段、真实 Unit 类型资格和通用能力查询待验。 |
| 输入资格与诊断位置 | 固定编译器使用公开 `kovenc check`，参考 checker 使用固定演算。图端从同一份演算语料独立建立借用事件并分析。两处主次字节锚点在固定编译器和图之间比较，参考 checker 对照规则与源码行。见 [差分运行器](../../scripts/loan_kernel/kernel_differential.py)。 | `.lk` 是有界离线语料。真实 Phase 2 产物接入后还要对照文件、调用身份及同码异因的分类。 |

本节是现有 Loan 切片的 A02/A03 定向复审。Phase A 要求的全量规则矩阵及其他原型的独立深审另有验收范围。

账本 `schema_version: 4` 以本次选中的语料数为 `applicable`。三个参与者均给出接受或拒绝结果时，
计入 `compared`；否则计入 `not_compared`，并以 `uncompared_by` 记录引擎与原始状态。
`engine_outcomes` 按引擎统计原始状态，可追溯 `OUT_OF_SCOPE`、`INVALID_GRAPH`、`ERROR`
和 `TIMEOUT`。同一用例的多个引擎状态允许并存，按用例计数时只进入一个 `comparison_outcomes`
类别。判定互异记为 `verdict_mismatch`，共同偏离固定预期记为 `expectation_mismatch`，
判定符合预期但诊断锚点有差异记为 `diagnostic_mismatch`。`d2_scope` 明记参考演算核对规则和行号，
冲突原因尚未验证。固定编译器的列号按 Unicode 标量比较，半开区间按 UTF-8 字节比较。
缺少语料文件或固定参考哈希不符时，运行器以配置错误退出。
[变异回归](../../scripts/tests/test_kernel_differential.py)覆盖移除 `LoanEnd`、错绑 owner 和调换诊断位置。

另可运行 `python3 -m scripts.loan_kernel.ir1_move_witness_replay --compiler "$KOVENC"`，核对上述十例中三个 L0131 拒例的先前消费位置。此命令单列结果。三方均可核对失效变量名；先前消费的字节范围由 v1 的 `value was moved here` 标签和独立图分别给出，K8 消息只提供变量名。#518 原 D2 仍按五项及其原有字段重放。

| 源码对 | 图上先前消费 → 本次访问（.lk） | v1 先前消费 → 本次访问（.ko） |
|---|---|---|
| `use-after-move` | `99..112 → 124..137` | `103..111 → 123..131` |
| `use-after-conditional-move` | `148..161 → 179..192` | `168..176 → 194..202` |
| `use-after-loop-backedge` | `180..193 → 180..193` | `200..208 → 200..208` |

以上均为各自产物中的半开 UTF-8 字节区间。在四份固定编译器上各三例吻合。循环中同一条转移语句可以在上一次迭代成功、本次失败。查询只在严格整值图恰有一个 `MOVE_UNAVAILABLE` 时追踪该根，从入口沿未发生失败的前缀传播，按块与语句序号区分消费点。合流中部分路径仍持值时，只有实际失败的路径参与来源比较。不同消费点、未初始化分支或重新开启的存储使来源不能唯一确定时，单列为未比较。可运行 `python3 -m unittest scripts.tests.test_ir1_move_witness scripts.tests.test_ir1_move_witness_replay` 复验；移除、改写或重复 v1 标签，以及将图来源换成错误位置均能触发差异。

### 2.8 A09 架构裁决候选

本候选以 [ADR-0032](../adr/accepted/0032-ownership-refinement-layer.md) 的细化与 SSA 构造边界为基线。
现阶段用独立图建立可比较的 Phase 3 和清理证据。正式启用新所有权图的条件遵循 J30。

- **输入与资格。** 构图候选读取同轮 Phase 2 已验证的函数体、所属 Unit、类型和泛型代换、已解析调用身份及实参模式、可追溯的 Place 根与字段身份；旧 Phase 3 的决定和析构计划仅供外部对照。Phase 3 接收结构通过的图，IR2 接收所有权通过的图，后续细化接收迁移切片要求的清理义务已校验的图。结构错图、范围外、用户拒绝和工具故障分别报告。
- **资源与控制流。** 每个资源身份从首次构造建立并随所有权转移保存。整值转移应在图上显式保存源 Place、目标 Place 和所在控制流位置。分支义务沿可达边分别取证。直线及无环分支首先验证身份，循环重入和复杂作用域按单独切片验收。
- **借用来源。** `from` 选择已解析的形参或接收者身份，各正常返回需要独立验证实际来源。调用边把被调方已验证的返回投影重定位到所选实参，绑定的结果保存来源与子 loan，结束顺序为结果、来源、owner 清理。生产接入需由类型化 Unit 证明调用目标和形参绑定；来源合流、包装转发、跨 Unit 与可路由失败边分别补证据。
- **诊断与交接。** 正常用户拒绝保留冲突访问和 loan 来源的真实字节区间。通过独立语义检查后的候选图只承载控制流及所有权语义。槽位、SSA 类型、调用 ABI 与 LLVM 仍归 ADR-0032 的细化及下游层。
- **备选路径及取舍。** 沿用全程现有事实管线能减少本轮接入工作，跨构造合流仍依赖现有交接表。读取旧计划可复用回归语料，产出的对照证据继承旧计划的筛选与决定。独立图需先验证身份、诊断和释放顺序，才能作为后续裁决输入。
- **批准与回退边界。** 首切片评审固定语料分母、规则档位、工具链、二进制与原型哈希，登记每项允许差异的裁决、性能测量条件和双宿主结果。生产切片和旧路径退役须等现行准入、独立分析与析构证据和正式 ADR 裁决。出现未解释的安全差异、错图或证据缺报时，暂停该切片切换，由当前生产路径承担权威。

有限轨迹候选核验已有单根循环的可重复测量，覆盖 10 万和 100 万个动态事件。样例、内核提交及整进程峰值见[有限轨迹核验的峰值内存](offline-kernel-development-plan.md#有限轨迹核验的峰值内存)。跨 Unit 分析与生产接入的成本仍需单独测量。

在较早的主干 `16b6ca37b7da789a2bb8cb1a4c9ff1518547c4d1` 上，独立 Rust package 可重放下表。输入中的类型、局部、调用和控制流事实由宿主手工提供。

| 要回答的问题 | 已验证的入口与范围 |
|---|---|
| 给定 CFG 上，使用或转移整值时是否必定持有资源？ | `ownership::check_flow` 对可达回边求不动点。成功交付可用性结论。无环入口 `graph::validate → ownership::analyze` 另交付可供清理分析使用的 `Checked`。 |
| 正常返回需要清理哪些资源？ | 对同一无环图，`cleanup::plan` 和 `verify` 覆盖预算内的全部返回路径；`plan_path` 重放一条完整路径；`uniform_returns` 核对同一出口的所有路径均有相同动作。10 个串联菱形有 31 个块，完整计划含 1,024 条返回路径。 |
| 循环重入后，清理或移交的是哪一次构造？ | `cleanup::trace::replay` 先检查整图可用性，再沿给定的有限返回轨迹区分同一初始化点的各次执行。轨迹验证覆盖该次执行的资源身份、交付和本地返回义务。任意轮数上的全部清理义务仍待验证。 |

在主干 `98d7f37f2b4efa06d1818842674a1899bf143b60` 可重放结构图、整值所有权、直接同步调用和正常返回清理。[离线切片与重放命令](offline-kernel-development-plan.md)

Rust 的 `field_values` 已按宿主提供的声明身份核对一级字段的复制、非 Copyable 字段移出被拒，以及整值交付后的字段访问被拒。一层 Shared 包装已核对被调方各正常返回的字段来源。带回边的整值可用性由工作列表验证，指定有限轨迹可按轮次区分动态资源，核对 Own 交付和显式存储关闭时的析构。两份固定编译器均重放了 0、1、2 轮的原生循环样例。[字段对照](../../scripts/loan_kernel/rust/tests/field_values.rs) · [包装来源](../../scripts/loan_kernel/rust/tests/wrapper_origins.rs) · [循环重放](offline-kernel-development-plan.md#有限循环轨迹的动态资源身份)

旧清理器遇到可能替换资源的不透明 `Inout` 调用时仍报告范围外。固定消费标记的包装变体可原生执行，原始 last-use 正例仍报 `UnsupportedNode`。共同出口的条件析构主例仍报 `ownership analysis contains deferred codegen facts`。在该提交上，字段和包装对照的声明身份由测试宿主给出；真实 Phase 2 输入及跨 Unit 包装仍待验证。生产接入仍需 J30 准入和独立 ADR。[包装原生对照](offline-kernel-development-plan.md#一层-shared-包装的原生对照) · [条件析构对照](#210-同一出口的条件析构验证)

首批差分分母与条件析构的原生工具错误分别见 §2.9、§2.10。

后续离线对照沿指定轨迹逐项核对离域清理。两份固定编译器实测了具名资源的循环转移和嵌套作用域的正常离域与提前返回。嵌套样例的两条路径分别由逐事件 Rust 重放和独立 Python 词法顺序推导核对。一般 Koven 源码的作用域边界仍由宿主提供。[嵌套离域与提前返回](offline-kernel-development-plan.md#嵌套作用域的正常离域与提前返回)

**Phase 2 宿主的验收边界。** 以主干 `c4d2b85471e41717f5c7ed075d348b4c0957ec9e` 为复查点。相对 `469cb08c32a7c583be77379c77d26d6ad58f2492`，字段借用与整值交付、双文件调用方两项已有源码输入。轮换 v1 前端时，从仓库根目录运行 `cargo test --locked --offline --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml --test whole_calls --test origins` 可重放下表中的字段交付和返回借用。固定编译器的差分和原生执行按各链接单独核对。

| 输入 | 宿主提取与内核判定 | 证据边界 |
|---|---|---|
| 单文件直接调用 | 按所选声明把整值实参映射到局部和形参，保留返回处移动的区间。[整值调用](../../scripts/loan_kernel/phase2_replay/tests/whole_calls.rs) | [方法接收者](../../scripts/loan_kernel/phase2_replay/tests/receiver.rs)的预留、实参求值和激活另测。 |
| 单层字段与整值交付 | [同次调用](../../scripts/loan_kernel/phase2_replay/tests/whole_calls/fields.rs)从源码取得所选字段、被交付的根和 Own 形参位置，核对同根冲突与不同根返回。[字段重借矩阵](offline-kernel-development-plan.md#更换编译器后重放-64-份字段重借源码)另计。 | [再次调用](offline-kernel-development-plan.md#从-phase-2-源码快照重放整值借用与交付)的 16 例中，4 例读取已移出根。该提交的内核标记整个字段表达式，v1 只标记字段名。 |
| 双文件返回借用 | [直线调用方](offline-kernel-development-plan.md#跨文件返回借用在调用方的最后使用)与 wrapper 同文件。交换文件加载顺序仍按实际来源核对最后读取和提前移动。 | 该入口要求 Own 消费函数与调用方同文件。其他文件的形参位置不能直接复用本文件坐标。 |
| 单文件分支 | [逐臂重放](offline-kernel-development-plan.md#调用方分支的三方重放)分别核对借用终点、冲突来源和未起借路径的移动。 | [仅一臂起借](offline-kernel-development-plan.md#单文件调用方只在一臂起借)的 234 例有静态对照。原样、仅真、仅假三个入口在两份固定工件上均遇到原生构建错误 `UnsupportedNode`。 |

上表之后，项目宿主已从同一快照提取直线调用方事件。调用方可与 wrapper 同文件，也可独占第三个文件。后者在六种文件加载顺序下核对最后读取和提前消费，两个固定工件另核对输出和拒绝区间。消费形参仍须与调用方同文件。跨编译单元的独立交付仍待验证。[三文件调用方证据](offline-kernel-development-plan.md#调用方独占第三个文件)

**纯移动与词法资源的混合清理计划。** 以主干 `0219a1b59a01e2d6b605af418cc54141ad069874` 为复查点。`cleanup::dag_flags` 和带回边的 `cleanup::flow_flags` 接受纯移动槽与词法资源混合的图。两类槽一起检查可用性、借用和存储开闭；纯移动槽的出口、覆盖和离域释放单列为立即释放，不进入词法析构顺序，与词法槽共用占用标志。无环计划由 Python IR2 按局部析构策略核对出口与覆盖释放。回边计划以同图改记为全词法后的计划为参照，参照计划逐路径对照轨迹。Phase 2 字段投影另核对回填与覆盖的纯移动根，以及省略 else 的单臂字段调用：词法第二根只在跳过调用的路径上析构，臂内同根冲突与返回已交付根分别与前端 L0135、L0131 一致。条件字段调用的原件仍因 deferred codegen facts 退出 2，此项没有原生对照。依赖 `graph::validate` 的其余清理查询仍只接受词法资源。全词法图跳过分流后，无环覆盖的专项测量回到基线水平。[立即释放](offline-kernel-development-plan.md#纯移动槽的立即释放) · [成本](offline-kernel-development-plan.md#混合标志计划的成本)

J30 的生产准入仍需独立裁决。基线轮换沿用 §2.9 的十例分母，§2.10 的共同出口原件保留单独的原生验收结果。

### 2.9 #518 首批离线切片验收基线

固定原型为 [#518](https://github.com/Halckon/Koven/pull/518) 的 head `c4737f091585904ab87b5412a664b6c1321f6039`，与主干合入点 `7c90d95cd58c89404e4cf23fe7753bf3974709dd` 的文件树一致。规则档位为 Guide v0.47 的 `V1_COMPAT`。重放使用 §2.6 固定的 macOS arm64 对照编译器，来源提交为 `5d9796386b09a5a513270e3e1a468f542920c33d`，Rust 1.96.0、LLVM 21.1.8，二进制 SHA-256 为 `4b90709355ec458a0170c1c067f02a3bad9cbd3e10136fabc13c0755707dbe52`。语料分母取固定提交中的 `CASES` 与各探针的 `FIXTURES`。报告记录用例输入身份，版本化原型由提交固定。

| 重放入口（`scripts.loan_kernel` 模块） | 固定范围 | 重放结果 |
|---|---|---|
| `kernel_differential`，账本 v4 | 五对 `.lk`/`.ko` 正反例。整值转移、分支合流、循环回边、直接同步共享调用及单层 `Int` 字段借用 | 三方判定 10/10。五个负例的诊断对照 5/5。参考演算只对照规则和行号。 |
| `ir1_exclusive_calls` | `Var` / `Val` 整值独占、不同根与同根共享 | 固定编译器与图 3/3，含两个拒绝。 |
| `ir1_receiver_calls` | 整值接收者保留、已结束的实参读、仍存活的共享实参、实参期移动 | 固定编译器与图 3/3，含两个拒绝。 |
| `ir1_borrow_returns` | 直接 `Borrow` 单来源及一层投影、调用后活性、每臂直接返回 | 固定编译器与图 5/5，含三个拒绝。 |
| `scripts.tests.test_ir1_reborrow`、`scripts.tests.test_ir1_cleanup` | 直接单层整值重借、显式整值转移、无环路径资源身份、普通返回与提前返回 | 图级检查。固定编译器 `run` 另外复验了两条返回路径上的留存与移出资源。 |

在固定提交的仓库根目录运行 `python3 -m scripts.loan_kernel.<模块> --compiler <固定 kovenc>`，重放表中前四行。用 `python3 -m unittest scripts.tests.test_ir1_reborrow scripts.tests.test_ir1_cleanup scripts.tests.test_kernel_differential` 重放图级和差分故障。运行 `kovenc run scripts/loan_kernel/differential_cases/cleanup-early-and-normal-return.ko` 时，两条路径均先由被调方析构留存资源，再由调用方观察并析构返回资源。固定 PR 的 [Python 3.9/3.12 原型矩阵](https://github.com/Halckon/Koven/actions/runs/46396518889) 双版本通过，本地同矩阵各通过 335 项。[主 CI](https://github.com/Halckon/Koven/actions/runs/46396518865) 15 项通过，5 项按路径条件跳过。[F5](https://github.com/Halckon/Koven/actions/runs/46396518897) 通过。

两方探针的参考演算为 `not_applicable`，正式 v2 为 `not_implemented`。当前验收保留错图、用户拒绝、范围外及工具失败的区别。真实类型化 Unit、包装转发、`Inout` 返回来源、合流后标志控制的清理、循环析构身份、部分移出及失败边均在该固定基线范围外。此基线是 J30 准入前的离线证据。

从 #593 的主干合入提交 `0f4f642ac8ec702af4e371ea91a38713b6ba46c7` 取干净的 `git archive`，在 macOS arm64 上使用 Rust 1.96.0、LLVM 21.1.8 和独立的 `CARGO_TARGET_DIR`，以 `CARGO_PROFILE_DEV_DEBUG=0 cargo build --offline --locked -p lang-cli --bin kovenc` 构建。实测二进制 SHA-256 为 `a86cee1e51abd66b236246e542d05ec11c7767fb81196e73a563bb052e577b81`。在该归档运行 `python3 -B -m scripts.loan_kernel.kernel_differential --compiler "$KOVENC" --compiler-revision 0f4f642ac8ec702af4e371ea91a38713b6ba46c7`，表中第一行的三方判定（D1）仍为 10/10，各五次接受、五次拒绝，五个负例的既定诊断对照（D2）为 5/5。[合入提交](https://github.com/Halckon/Koven/commit/0f4f642ac8ec702af4e371ea91a38713b6ba46c7)

### 2.10 同一出口的条件析构验证

与 §2.9 的两个独立返回出口相比，本例有唯一的 `join → Return`。`original` 和 `unrelated` 都带 `deinit`，第一臂把 `original` 移交给拥有参数，另一臂保留。独立图仅在保留路径为 `original` 产生清理义务，对 `unrelated` 在两条路径都产生义务。手写候选在 `join` 按声明逆序放置析构动作，`original` 由自己的 `DropFlag` 控制。图级检查接受候选，对错用另一 owner 的标志、移出后未清空标志、漏析构、双析构均给出拒绝。旧 IR2 校验器只核对手写候选，独立路径义务生成在禁用它与旧 checker 时运行。单独的参考演算对照也给出先无条件析构 `unrelated`、再按 `if_owned` 析构 `original` 的计划。重放命令为 `python3 -m unittest scripts.tests.test_ir1_cleanup`。 [图级回归](../../scripts/tests/test_ir1_cleanup.py) · [参考演算语料](../../scripts/loan_kernel/differential_cases/cleanup-conditional-after-join.lk)

Rust 离线回归以 #527 合入点 `6d8c6ed6d25070d8312aa1b9767922661730921a` 的 `cleanup::conditional_returns` 为基线。三个前驱各选八种保留、移出、重新初始化或转移操作，另设一个提前返回。预期直接取自每臂的槽位和资源身份表。512 张图中，240 张在两个出口都得到预期的清理动作与顺序；其余 272 张在合流出口的同一 owner 上可能持有不同初始化点的资源，均报告该身份歧义。该对照验证无环图摘要，原生主例的执行结果另列如下。 [Rust 回归](../../scripts/loan_kernel/rust/tests/uniform_returns.rs)

从临时目录对同一 `.ko` 主例运行 `kovenc check` 和 `kovenc run`，§2.9 固定编译器和 `7c90d95cd58c89404e4cf23fe7753bf3974709dd` 重建的主干编译器均以状态 2 结束，报告 `ownership analysis contains deferred codegen facts`。主干对照在 macOS arm64 用 Rust 1.96.0、LLVM 21.1.8 和 `CARGO_PROFILE_DEV_DEBUG=0 cargo build --offline --locked -p lang-cli --bin kovenc` 构建，二进制 SHA-256 为 `f277132aa201610435454bc37f9ee503b17549309c576a5f62e6697dacf0059f`。去掉分支移动、改成两臂都移动、去掉 `deinit` 的三个控制变体在两个编译器上均能原生执行。主例记录为工具错误，未计入 §2.9 的对照分母，析构次数和次序的原生等价尚未验收。本轮新增测试后，本地 Python 3.9 和 3.12 的原型矩阵各通过 337 项。 [Koven 源码](../../scripts/loan_kernel/differential_cases/cleanup-conditional-after-join.ko)

将[重初始化源码](../../scripts/loan_kernel/differential_cases/cleanup-reinitialized-after-join.ko)和[预期输出](../../scripts/loan_kernel/differential_cases/cleanup-reinitialized-after-join.stdout)复制到临时目录，运行 `<kovenc> check cleanup-reinitialized-after-join.ko`、`<kovenc> run cleanup-reinitialized-after-join.ko > actual.stdout`，再用 `cmp actual.stdout cleanup-reinitialized-after-join.stdout` 比对。两份固定编译器都通过这三步。消费臂在 `join` 前析构调用形参中的旧资源；共同出口两次都先析构 `unrelated`，随后分别析构分支中新建的 `replacement` 和入口创建的 `original`。Rust 的 `plan_path` 用各自的初始化点区分这两次清理；只把两条路径上的资源身份对调，`verify` 即拒绝。 [资源身份回归](../../scripts/loan_kernel/rust/tests/uniform_returns.rs)

原生复验保留相同的 `main`，按 `moved` 和 `retained` 两次调用分别观察资源。下表每行都从原始 `.ko` 单独修改，两份固定编译器的 `check` / `run` 退出码一致。成功行仅列 `deinit` 打印的资源名，次序为实际执行次序。

| 对原始源码的修改 | 退出码 | `atJoin(true)` 的析构 | `atJoin(false)` 的析构 |
|---|---|---|---|
| 保留单臂消费和共同出口 | 2 / 2 | 无原生执行 | 无原生执行 |
| 将 `consume(original)` 改为 `println("keep")` | 0 / 0 | unrelated → original | unrelated → original |
| 在 `else` 中也调用 `consume(original)` | 0 / 0 | original → unrelated | original → unrelated |
| 将消费改为局部转移 `val moved = original` 后打印 `"transfer"` | 2 / 2 | 无原生执行 | 无原生执行 |
| 在原消费后打印 `"join"` 并立即 `return`（[固定源码](../../scripts/loan_kernel/differential_cases/cleanup-conditional-early-return-control.ko)） | 0 / 0 | original → unrelated | unrelated → original |
| 把 `original` 改为 `var`，在原消费后执行 `original = Resource("replacement")` | 0 / 0 | original → unrelated → replacement | unrelated → original |

两行状态 2 均报告上述 deferred codegen facts。提前返回对照验证了两个独立出口上的次数与次序。重初始化对照验证了原生执行可以在同一出口析构不同初始化点的资源，此情形超出 Rust 单身份条件摘要的表示范围。

提前返回一行另有[逐字节输出基线](../../scripts/loan_kernel/differential_cases/cleanup-conditional-early-return-control.stdout)。在开发计划登记的三份[固定编译器](offline-kernel-development-plan.md)上分别运行下面的命令，对照的 `check` 和 `run` 均退出 0，stderr 为空，九行 stdout 完全相同。同批复跑公共合流原例，六次命令均退出 2，stdout 为空，仍报上述诊断。

```sh
case_dir=scripts/loan_kernel/differential_cases
control="$case_dir/cleanup-conditional-early-return-control"
output=$(mktemp)
"$KOVENC" check "$control.ko" && "$KOVENC" run "$control.ko" > "$output" && cmp "$control.stdout" "$output"
```

轮换 v1 工件时，可在仓库根目录运行 `python3 -m scripts.loan_kernel.cleanup_drift_replay --compiler "$KOVENC"`，用同一编译器分别检查并执行原例和提前返回正控。报告包含编译器、样例、预期输出的 SHA-256 和四条命令的实际结果。正控输出须逐字节匹配上述九行。原例的两条命令都报告各自已知的 deferred 错误时记为 `KNOWN_DEFERRED`，两条命令都成功且输出次序与正控一致时记为 `RECOVERED`。这两种结果的命令退出码均为 0，调用方通过 JSON 的 `status` 区分。部分恢复、错误原因改变或输出内容不同均报 `FAILED` 并以非零退出。

用 §2.9 的 #593 工件重放，原件（SHA-256 `81d8a0cc78a02286cfc7da466e15517556a9a1dfedaa9aa4574e978266b9af23`）仍为 `KNOWN_DEFERRED`。提前返回正控的 `check` / `run` 都退出 0，九行输出逐字节匹配。六格实验的每份源码均从原件复制，只修改 `atJoin` 的两个位置。先在 `if` 的消费臂右花括号后按表中每行选择 `else` 写法，再在共同的 `println("join")` 后按列决定是否另起一行写 `return`。在临时目录分别对每份文件执行 `kovenc check` 和 `kovenc run`，表中为两个命令的退出码。

| 消费臂后的写法 | 自然到达函数末尾 | 共同出口显式写 `return` |
|---|---|---|
| 省略 `else` | 2 / 2（原件） | 2 / 2 |
| `else {}` | 2 / 2 | 0 / 0 |
| `else { println("retain arm") }` | 2 / 2 | 0 / 0 |

四格退出 2 时 stdout 均为空，stderr 均报告 `ownership analysis contains deferred codegen facts`。两格成功时 stderr 均为空，`check` 无输出。空 `else` 的 `run` 依次打印九行 `moved → consume → original → join → unrelated → retained → join → unrelated → original`。打印型 `else` 在 `retained` 下一行多打印 `retain arm`。两者均以换行结束。用旧提交 `728508a6a9945587526865b741e373752c982a1c` 的工件重放相同的六份输入，六格都是 2 / 2。两份工件之间可观察到的恢复仅限表中带显式 `else` 和尾部 `return` 的两格。[原件](../../scripts/loan_kernel/differential_cases/cleanup-conditional-after-join.ko) · [九行预期输出](../../scripts/loan_kernel/differential_cases/cleanup-conditional-early-return-control.stdout)

在原始 `.lk` 的参考生成图上，沿两个调用的正常边分别重放消费臂与保留臂，按实际 `SetFlag` 写入决定每条 `Drop` 是否执行。Rust 回归将共同出口的守卫、动作顺序及两臂的实际 owner 序列与生成图逐项比较。消费臂只有 `unrelated`，保留臂依次为 `unrelated`、`original`。交换出口两条 `Drop` 后，旧 IR2 校验器仍接受，但顺序对照会失败。调用失败边和原生运行各自保留独立的验收范围。 [生成图观察器](../../scripts/loan_kernel/rust/tests/generated_drop_oracle.py) · [Rust 对照](../../scripts/loan_kernel/rust/tests/uniform_returns.rs)

#### 声明顺序与工件轮换

从仓库根运行 `python3 -m scripts.loan_kernel.cleanup_drift_replay --compiler "$KOVENC" --declaration-order`。此模式只对两份变体各执行一次 `check` 和 `run`。两份都保留显式空 `else` 和公共出口的无值 `return`，只交换相邻的两条局部声明，构造顺序也随之改变。默认命令继续单独判定 #519 原件和提前返回正控。#518 的十例分母不变。

[离线输出回归](../../scripts/loan_kernel/phase2_replay/tests/source_cleanup/guarded_output.rs)按两条路径推导次序。消费路径始终在被调方释放 original。保留路径按声明逆序析构，因此交换声明后预期只改变最后两行，依次打印 original、unrelated。两份预期都包含末尾换行，共 71 字节。

| macOS arm64 工件源码提交 | 先声明 original（输入 SHA-256 前缀 `067a941bc0f6`） | 先声明 unrelated（`23e7f3dbe860`） |
|---|---|---|
| `728508a6a9945587526865b741e373752c982a1c` | KNOWN_DEFERRED | KNOWN_DEFERRED |
| `b71aa5d43a89d1202d57a493e9607b90e40838fa` | MATCHED | KNOWN_DEFERRED |

报告记录实际编译器哈希和每例的源码、预期输出哈希。两命令成功且输出逐字节吻合记 `MATCHED`。两命令分别精确复现已知延后错误记 `KNOWN_DEFERRED`。两例同类时汇总沿用该状态，各占一例时为 `MIXED`，这三种汇总均退出 0。其他结果或工件变化记 `FAILED` 并非零退出。比较工件时须读取每例状态。先声明 original 的成功只适用于该写法。先声明 unrelated 的预期仍缺原生成功证据。两份工件的 #519 原件历史记录均为 `KNOWN_DEFERRED`。

#### 两个 owner 在同一出口的清理

在同一份 `atJoin` 源码中，只更换 `if` 的两臂，保留两个带名析构输出的资源和公共的 `println("join")`。四份[已固定的 v1 工件](offline-kernel-development-plan.md)分别运行以下三组 `kovenc check` 和 `kovenc run`，同组结论一致。表中列出输入 SHA-256 的前 12 位，左右分别对应 `atJoin(true)` 与 `atJoin(false)`。

| 两臂交付的资源（按顺序） | 控制流 | 输入 SHA-256 前缀 | v1 观测 |
|---|---|---|---|
| original ／ unrelated | 公共出口 | `95cda3dbdfd7` | 两个命令均退出 2，stdout 为空，各自报告原例的 deferred codegen facts。 |
| original ／ unrelated | 左臂打印 join 后提前返回 | `715d516b20ba` | 两个命令均成功。左臂在 join 后析构 unrelated，右臂在 join 后析构 original。 |
| original、unrelated ／ unrelated、original | 公共出口 | `47d5cd2c407f` | 两个命令均成功。每次 consume 后立即打印对应资源名，顺序随分支反转。两次 join 后均无额外析构。 |

第一组两臂的消费次数相同，到达出口时留下的资源身份不同。第二组给出了这两个资源各自的实际析构输出。第一组公共出口的原生析构次序仍待验证。第三组保留公共出口且消费顺序不同，在两臂都已交付全部资源时能实际运行。

[Rust 回归](../../scripts/loan_kernel/rust/tests/flag_plan/mod.rs)在两张手写中立图上检查四条路径的初始化身份、Own 实参交付顺序以及出口留下的资源。第一组的公共出口按 unrelated、original 的逆声明序分别检查两个持有标志；第三组的公共出口没有清理动作。两份标志计划也通过 Python IR2 核验。可用 `cargo test --locked --offline --manifest-path scripts/loan_kernel/rust/Cargo.toml --test replay joined_calls_distinguish` 复验。

用下列片段从仓库根目录生成三份控制源码，随后在输出目录对各文件运行固定工件的 `check` 和 `run`。文件使用 LF 换行。

```python
from pathlib import Path
from tempfile import mkdtemp

src = Path("scripts/loan_kernel/differential_cases/cleanup-conditional-after-join.ko").read_bytes()
old = b"    if (flag) {\n        consume(original)\n    }"
assert src.count(old) == 1
out = Path(mkdtemp())
for name, left, right in [
    ("split", "consume(original)", "consume(unrelated)"),
    ("early", 'consume(original)\n        println("join")\n        return', "consume(unrelated)"),
    ("empty", "consume(original)\n        consume(unrelated)", "consume(unrelated)\n        consume(original)"),
]:
    arms = f"    if (flag) {{\n        {left}\n    }} else {{\n        {right}\n    }}"
    (out / (name + ".ko")).write_bytes(src.replace(old, arms.encode()))
print(out)
```

### 2.11 B02/B03 由现有投影到 E2、E3 的对应关系

以 §1.4 的主干右端为准。[通用投影](../../crates/lang-frontend/src/ownership_checking/kernel_projection/mod.rs)的 `project_function` 从同一 Unit 的源码、AST、名称、类型和顶层声明生成 `Projection`。[中立输入](../../crates/lang-frontend-kernel/src/input.rs)只携带判定所需信息，外层及每个 lambda 各有 `Input`，由 [`Projection::check`](../../crates/lang-frontend/src/ownership_checking/kernel_projection/verdict.rs) 合并，含循环首轮、回边与捕获失败的优先顺序。[离线宿主](../../scripts/loan_kernel/phase2_replay/tests/general_input/mod.rs)已调用这套投影。

#### B02 可校验的最小图

1. **身份与来源。** 每个函数图关联同轮源、声明和类型结果。块、局部、借用、调用序号都只在所属图内有效。跨函数对照保留源文件、真实声明、调用点、实参位置与所选形参，不用类型相同或名称相同代替身份。`Statement.span`、`Block.span` 相对单源 `source_len`，`Argument.name` 可定位 `&` 后的名称。SPEC-1083 新增 `Root::Captured` 和 `Op::MoveCapture` 以保留捕获权限及移出原因。中立输入没有独立的去糖来源字段，§2.4 仍是候选要求。
2. **CFG。** 每个块有有序操作和一个出口。现有内核只有 `Edge::{Goto,Branch,Return}`，分支边按位置区分，循环靠回边，`Projection.bodies` 标记循环头和体入口。同步调用在块内表示。候选图还需标明条件和边的源码由来，才能对照短路、提前返回、`break`、`continue` 和正常耗尽。改变边或槽位后重新求可达性、可用性、借用与清理，不能沿用原检查结论。
3. **Place。** 根按符号或显式临时槽分配 `LocalId`，和本次初始化的资源身份分开。`Local` 保存类型表下标、可变性、显式存储寿命及 `Root::{Owned,Shared,Exclusive}`。`Argument.field` 至多携带一级 `FieldPlace`，含声明区间、所属类型、字段类型与 `FieldAccess`。代理槽、折算字段和保守整根访问只用于已支持的冲突判定。§2.2 的变体、任意层索引与解引用不能由此恢复。
4. **操作与阶段。** 结构层核对引用、区间和边形状。所有权层在可达前驱上合流，检查槽的存储、可用性、借用冲突及子借用先结束。区分投影范围外、内核 `Invalid` / `Unsupported` 与用户 `Reject`。只对该清理查询支持且所有权已通过的图展开 IR2，按路径核对每个初始化实例的消费或释放、条件和可观察顺序。`graph::validate` 的无环词法资源入口不能覆盖 `check_flow` 的全部输入，[`flow_flags`](../../crates/lang-frontend-kernel/src/cleanup/flags.rs) 可处理回边，但不接受借用局部或两阶段接收者等操作。

[Python 原型](../../scripts/loan_kernel/ir0_graph.py)把 `Goto` 目标放在 `target`，`Branch` 的两个后继或 `Switch` 的非空后继序列放在 `targets`。`Call` 和 `CheckedOp` 必须有 `normal_bb`，可另有 `failure_bb`。`Fail` 只能有可选失败边，`Return` 与 `FatalAbort` 无边。实测旧版删除 `Goto` 后继可以让未清理的资源绕过出口检查。[结构回归](../../scripts/tests/test_ir0_graph.py)在进入 IR2 前拒绝缺边、错位边，另验证有失败边时可发现漏析构。这里的失败边只服务离线模型，现行进程 abort 不展开栈。

#### B03 事实的生产者、消费者与缺口

普通 Unit 的 [`UnitPreflightFacts`](../../crates/lang-frontend/src/ownership_checking/preflight.rs) 提供预检查询，[`UnitLoweringFacts`](../../crates/lang-frontend/src/ownership_checking/lowering_facts.rs) 继承前者并提供降低查询。`CompilationUnitOwnership` 经校验后交付，先核对同一 typed 产物、无阻塞诊断与 deferred。[`RefineInputs`](../../crates/lang-codegen/src/ssa/refine.rs) 仍包含 AST、名称、类型、owned、实例与调用计划。[函数体选择](../../crates/lang-codegen/src/ssa/unit_lower/planned_body.rs)保留 [`Refine / OwnedNested / Compatibility`](../../crates/lang-codegen/src/ssa/refine/route.rs)。下表用现行事实作对照基准，不把旧判定、loan 或 drop 计划喂给参考检查器。

| 图上的问题 | E2 普通 Unit 事实 | E3 当前使用方式与候选图需保留的信息 |
|---|---|---|
| 谁拥有哪一处存储 | `bindings()`、`formed_owned_locals()`、[`UnitLoanTarget`](../../crates/lang-frontend/src/ownership_checking/compilation_unit/loan.rs) | `Place / This / Temporary` 分别关联具名根、接收者声明和临时表达式。[`UnitOwnershipPlace`](../../crates/lang-frontend/src/ownership_checking/compilation_unit/place.rs) 有字段前缀和完整索引后缀。只保留根会丢失不相交字段，只保留末项会丢失 backing |
| 值怎样到达目标 | `value_deliveries()` 的 `Copy / Move / Temporary` 及 `field_replacements()` | 对应 `Init / Copy / Move / Transfer` 和覆盖。内核以 `Move` 加类型分类处理复制，`ReplaceFresh / ReplaceFrom` 区分新建与沿用实例。Refine 还要核准旧值释放点、实参位置和真实交付目标 |
| 调用在哪一步发生 | `call_argument_contracts()`、`call_argument_completed()`、`call_may_dispatch()`、`call_site_was_entered()` | `CallUnit` 按求值顺序保留参数模式，`Input.callees` 只是签名表。`ROp::DirectCall` 另需 Phase 2 选定的声明和具体实例。实参提前退出只清理已求值前缀，不产生派发 |
| 借用何时建立与激活 | `loans()`、`receiver_fact()` 的 `is_receiver_reservation()` 和 `activation_point()` | `BorrowOpen / BorrowUse / BorrowClose` 表达局部持有，`CallUnit.reserved_receiver` 表达两阶段调用。核对实际进入点，提前退出不得激活。Refine 的 `BorrowBegin / BorrowEnd` 必须保留来源及先后 |
| 返回后延续哪条借用 | `borrow_return_origins()`、`borrow_results()`、`borrow_binding_transports()`、`borrow_call_handoffs()`、`direct_call_loan_ends()` | `UnitLoanFact.end_span()` 仅给出调用末端。`BorrowCall / RangeCall`、`BorrowReturn / RangeReturn` 仍需唯一来源、父子关系、逐边真实结束事件和最后一次使用 |
| 哪条边清理哪个值 | [`UnitDropFact`](../../crates/lang-frontend/src/ownership_checking/compilation_unit/drop_point.rs) 的 point、target、value_origin，`iteration_cleanup_at()` | `BranchExit / ControlTransfer / LoopExit / CallReturn` 等映射到实际经过的边或程序点。迭代的有序动作只消费一次。`StorageDead` 只能标记离域，不能代替覆盖、提前释放或带条件的 `Drop` |
| 闭包由哪次形成 | `closure()`、`captures()`、`callable_origin()`、`callback_cleanup()` | `Escape` 和独立 lambda 判定只覆盖部分语义。`CallableInvoke`、调用者持有的环境与清理仍需选中分支、动态实例、捕获槽及实际调用点 |

**已有工作的接续点。** 旧 E2、E3 工作树分别基于 `cb82d1d89`、`0fbcdb56c`。其中嵌套 List → Range 和独立根覆盖时保留 Range 别名两组改动在主干已有 `5a13d2050`、`49bd994ad`。沿用 [`NestedRangeBinding`](../../crates/lang-frontend/src/ownership_checking/compilation_unit/nested_range_binding.rs) 和 [Refine 核验](../../crates/lang-codegen/src/ssa/refine/inline_range.rs)，按 `carrier → second → first` 结束，核对原始根和随后消费。另一组沿用[别名替换校验](../../crates/lang-frontend/src/ownership_checking/preflight/alias_range_replacement.rs)，分别追踪被覆盖根和仍借用的根。相同主题不代表旧树全部差量已经合入。

集成树 `73871a94e` 的本地清单和待验样例只供追溯。另线 `3a25cfd14` 相对本窗口新增 `map_callback_choice`、`thin_owned_delivery_at`、`thin_owned_forward_at` 等查询，并有 LP-01 双根逐边清理、CB-03 单个 Int 快照同步转交的有界工作。保留该线的来源和实际调用证明，不在主干复造，不计入本窗口交付或样本。

**最小离线下一步。** IR1 复用 [`general`](../../scripts/loan_kernel/phase2_replay/tests/general.rs) 的直线、分支、循环和形参模式正反例。先对同一源码和声明补齐诊断码、主区间起止与冲突来源的对照。`c073a0695` 双方拒绝时仅比较主区间起点，不能由此声称诊断等价。IR2 复用 [`source_cleanup`](../../scripts/loan_kernel/phase2_replay/tests/source_cleanup.rs) 的消费、保留和重初始化两臂，对照同轮公开 drop 事实和图上动作的实例、次数、顺序。缺失成功事实单列，禁止把工具错误计入一致。移除消费标志清零、漏掉替换值清理、互换同签名调用目标都应使各自对照失败。

本次定向重放 `general` 两项及 `source_cleanup` 四项通过，其中含 [调换目标](../../scripts/loan_kernel/phase2_replay/tests/source_cleanup/call_targets.rs)、[声明顺序](../../scripts/loan_kernel/phase2_replay/tests/source_cleanup/guarded_output.rs)和两种清理故障注入。它们验证离线投影、图与预期轨迹，尚未完成同轮 E2/E3 全链路差分或原生验收。[SSA verifier](../architecture/ssa-codegen-runtime.md) 继续检查产物不变量，调用目标与轨迹保真另验。

## 3. 多阶段路线图生成脚本扩展设计（之十三 §6）

按[演进总纲之十三](evolution-13-implementation-roadmap.md) §6（2026-11-11 用户决定：v1 之后每个阶段各用一份路线图文件，在该阶段入口条件满足时建立），现行 `scripts/gen_roadmap.py` 只读取单一 `docs/roadmap/v1.json`。未来立 Spec 扩展该脚本时固定以下约束：

1. **文件组织**：
   - 保持 `docs/roadmap/v1.json` 及其生成的 `by-stage.md` / `by-area.md` / `by-phase.md` 原样不变；
   - 后续阶段启用时新增 `docs/roadmap/stage1.json`、`stage2.json`……各自生成 `stage1-by-stage.md` 等视图，并由 `scripts/check_docs.py` 统一校验“无过期生成视图”。
2. **条目编号防冲突（之十三 §6 硬约束）**：
   - v1 已占用裸编号 `L1–L21`、`S1–S7`、`X02–X12`、`V1–V6`；
   - 阶段一及之后的路线图 JSON 中，所有步骤条目 ID **强制带路线前缀**（例如 `RL-L0`、`RL-L3`、`RC-C0`、`RS-S2a`、`RU-U1`、`RX-X0a`、`RIR-IR1`、`RF-F3`），由 `gen_roadmap.py` 的 schema 校验直接拒绝与 v1 撞名的裸编号。
3. **跨阶段入口显式引用**：每份后续阶段 JSON 的 `meta.entry_gates` 字段显式声明前置阶段 ID 与必过门槛（如 `stage1.json` 声明 `v1.0` + `P1/E2/E3/E5`），防止在入口未满足前提前激活条目。

**多阶段路线图离线校验原型（2026-11-28）**：上述防撞名、路线前缀、入口门槛与依赖无环约束已在非规范原型 `scripts/loan_kernel/ir0_roadmap_schema.py` 与 `scripts/tests/test_ir0_roadmap_schema.py`（3 组单测，只读对接真实 `docs/roadmap/v1.json`）中固化可复跑。

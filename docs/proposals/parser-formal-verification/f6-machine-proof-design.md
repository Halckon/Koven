# F6：局部机器证明前置设计与首片选型方案

> **性质**：非规范前置设计与收口索引 · **状态**：64 片 F6 双轨证明全部完成并归档（`SPEC-0490`/`0492`/`0498`–`0500`/`0505`–`0510`/`0512`–`0526`/`0529`–`0566`，累计 390 条 Lean 4 模型定理 / 185 个 Kani harness） · **读取时机**：查阅 F6 证明范围、工具路线、证据边界与已归档切片账本时 · **唯一真源**：各归档 Spec 验收账本；本页维护总体选型与证据边界

基点：`main@f3b9cc5ad28ffe8db95ff16a0ebda8b70f182ce7`，Guide v0.47。
本设计严格遵守[主计划](../parser-formal-verification-plan.md#5-分阶段执行与退出条件)与[验证合同 §4](contracts/validation.md#4-文法证据与版本合同)：
**不引入外部证明器依赖，不修改生产 Rust 代码，不宣称任何算法已取得 G4 证明。**
在无精化证明连接模型与生产 Rust 代码前，纯模型定理只能记为模型级证明，有界模型检验只能记为有界验证，二者均不得冒称全输入生产 G4。

## 1. 候选稳定算法评估与首片选型

从当前已稳定、边界清晰的 Parser 恢复内部模块中筛选出 3 个候选算法：

| 候选 | 生产源码定位 | 核心规模 | 现有证据上限 | 形式化适配度与建议 |
|---|---|---|---|---|
| **候选 A（推荐首片）**：`angle_group_closers` 反向 8 状态位掩码 DP 与前向 `OrdinaryGroups` 等价性 | `crates/lang-frontend/src/parser/engine/recovery.rs`（`angle_group_closers`，L594–645）与 `ordinary_groups.rs`（`OrdinaryGroups::visit_group`，L165–207） | ~50 行纯整数/位掩码 DP + ~35 行栈状态机，零外部副作用 | `angle_group_tests.rs` 仅穷举长度 `n = 5`（$6^5 = 7{,}776$ 组，属于 `tested` 级有限见证） | **首选**：规约天然是无限长数学等价定理（`∀ n ≥ 0`），状态空间极紧凑（`active ∈ 0..8`），无词法/语法回调依赖，且最容易同时对接 Lean 4 模型归纳与 Kani 直接 Rust 检验 |
| **候选 B（次选第二片）**：`OrdinaryGroups` / `GroupClosers::confirmed_closer` 栈计数不变量与边界单调性 | `crates/lang-frontend/src/parser/engine/recovery/ordinary_groups.rs`（L1–344） | ~340 行，含 `RecoveryBoundaries`、4 项水位、`confirmed_closer` 与 `skip_before_closer` | `separator_tests.rs` 与 `parser_block_line_continuation/group_boundary.rs` 有限用例 | **次选**：适合作为候选 A 之后的第二片；依赖 `Stops` 位掩码与 `starts_block_statement` 词法前瞻，抽象边界略宽 |
| **候选 C（暂缓）**：`LexicalRecoveryIndex` 词法 owner 栈健全性与 `recover_declaration_tokens` 良基终止性 | `crates/lang-frontend/src/parser/engine/recovery.rs`（L53–380、L669–980） | >600 行，耦合 `strict_trials`、`lambda_headers`、`file_angle` 与多处回退 | 线性访问计数与对抗性矩阵 | **暂缓**：耦合面广、Rust 切片与可变状态复杂，不适合作为首个机器证明切片 |

## 2. 首片（候选 A）精确输入域、可信前提与源码对应

### 2.1 精确输入域

对 `angle_group_closers(lexed, terminals)` 剥离词法过滤层后，核心算法作用于有限分隔符序列：

- **分隔符种类**：`Kind ::= Paren (0) | Bracket (1) | Brace (2)`，对应 `group_delimiter(symbol)` 返回的 `kind ∈ {0, 1, 2}`。
- **开闭方向**：`Opening ::= true (opener) | false (closer)`。
- **核心输入序列**：`D : List (Nat × Kind × Bool)`，其中首分量 `raw` 满足严格单调递增（`∀ p < q < D.length, D[p].raw < D[q].raw`），对应源码中 `delimiters: Vec<(usize, usize, bool)>`。
- **祖先活动集合**：`active ∈ {0, …, 7}`，第 `k` 位为 `1` 表示当前存在至少一个未闭合的 `kind = k` 祖先分组（`shape = 1 << kind`）。

### 2.2 显式可信前提（TCB）

以下边界不在候选 A 首片定理内，必须作为显式前提登记：

1. `GroupOwners::outside_lexical_symbol` 已正确屏蔽字符串/插值内部符号并按序推进 `TerminalOwnerEvent`，产出纯顶层普通分隔符子序列。
2. `delimiters` 中的 `raw` 下标由 `lexed.lexemes().iter().enumerate()` 生成，严格递增且所有 `raw < lexed.lexemes().len()`。
3. 目标平台 `usize` 满足 `delimiters.len() + 1` 不发生整数溢出（在 64 位宿主上由输入长度受内存上限约束保证；Kani 轨道可在有界输入下直接验证无溢出）。

### 2.3 核心证明义务（P1–P4）

| 编号 | 命题名称 | 数学陈述（对任意长度 `n = D.length` 与任意 `D`） | 对应 Rust 源码位置 |
|---|---|---|---|
| **P1** | **边界表有界与无越界** | `∀ i ≤ n, ∀ active < 8, i ≤ boundaries[i][active] ≤ n`；且当 `closes(end, kind)` 为真时必有 `end < n`，从而 `delimiters[end]` 与 `matched[raw]` 永不越界 | `recovery.rs:610–642` |
| **P2** | **8 状态祖先转移主引理** | 对任意起点 `i ≤ n` 与任意祖先位掩码 `active < 8`（等于某个外层栈 `S` 的非零计数集合），`boundaries[i][active]` 精确等于：从 `i` 起以空局部栈在祖先掩码 `active` 下向前扫描（遇到 opener 压入局部栈；遇到 closer 时若局部栈中存在同类 opener 则先按栈规则弹出直至闭合该同类 opener），首次遇到「局部栈中不存在同类 opener，且为属于祖先的闭合符（`!opening ∧ (active & (1 << kind) ≠ 0)`）或孤立右花括号（`!opening ∧ kind == 2`）」时的下标（若始终未遇则为 `n`） | `recovery.rs:616–635` |
| **P3** | **反向 DP 与前向 `OrdinaryGroups` 无限长等价（主定理）** | 对任意 `i < n`，若 `D[i] = (raw_i, kind_i, true)`，则反向 DP 写入的 `matched[raw_i]` 等于从 `i` 起新建空 `OrdinaryGroups::default()` 逐个执行 `visit(raw, symbol)` 后首次返回 `Some(raw_i)` 时的闭合符 `raw`（若从未返回则为 `None`） | `recovery.rs:636–642` ↔ `ordinary_groups.rs:177–207` |
| **P4** | **`NonZeroUsize` 编码无损性** | 若 `D[i]` 为 opener 且存在匹配 closer `D[end]`，则必有 `i < end`；结合 `raw` 严格单调递增可得 `D[end].raw ≥ 1`，故 `NonZeroUsize::new(delimiters[end].0)` 永不返回 `None` | `recovery.rs:639` |

> **关键证明结构**：P2 对 `n - i` 做逆向强归纳（因为 `opening` 分支先跳到 `end = boundaries[i + 1][active | shape]`，再在 `closes(end, kind)` 时递归读取 `boundaries[end + 1][active]`，其中 `i < end + 1 ≤ n`，归纳度量严格递减）。由 P2 令 `active = 1 << kind_i` 即可直接推出 P3，将 `angle_group_tests.rs` 目前仅覆盖 `n = 5` 的有限穷举提升为对所有 `n ≥ 0` 成立的数学定理。

## 3. 工具选型对比与推荐双轨方案

本机当前未安装任何证明器（已实测 `lean`/`lake`/`coqc`/`kani`/`z3` 均不在 `PATH`）。正式启用前，各候选工具权衡如下：

| 工具 | 能证明的性质 | 生产 Rust 对应方式 | 成本与局限 | 证据等级 |
|---|---|---|---|---|
| **Lean 4** | P1–P4 的**无限长（`∀ n ≥ 0`）**机器检查定理 | 独立数学模型（`formal/parser/f6_angle_groups/`，零 Mathlib）+ 路径触发 CI 校验 | 无法自动验证生产 Rust 编译器语义，存在“模型 ↔ Rust 源码”的人工精化审查间隙 | `proved (model, unbounded)`（**非**生产 G4） |
| **Kani** | 直接对生产 Rust 函数验证无 panic、无越界、无溢出及 P3 等价性 | `#[cfg(kani)]` harness 直接调用生产 `angle_group_closers` 与 `OrdinaryGroups` | 受 CBMC 展开深度限制，仅能覆盖有界长度（如 `n ≤ 8` 或 `n ≤ 12`） | `validated (bounded Rust, n ≤ K)` |
| **Verus / Creusot** | 直接在 Rust 源码或其翻译层做无限长演绎证明 | 需按工具注解重写 Rust 子集或维护专用工具链镜像 | 对现有 `rustc 1.96.0` 与 workspace 依赖治理侵入过高，首片维护成本过大 | 暂不推荐用于首片 |

### 推荐策略：Lean 4 + Kani 双轨并行 + 路径触发的轻量真实 CI

不采用“原始源码文本哈希失效门禁”（注释、格式调整或变量重命名都会引发高频误报，且无法提供语义验证）；改为由 **路径触发的轻量真实 CI** 直接运行双轨校验：

1. **目录与依赖隔离**：
   - Lean 4 证明工程放在独立顶层目录 `formal/parser/f6_angle_groups/`，**仅依赖 Lean 4 核心库（零 Mathlib）**，不加入 `Cargo.toml` workspace，零 Cargo 依赖变更。
   - Kani harness 仅放在 `#[cfg(kani)]` 条件编译块内，不影响常规 `cargo build` / `cargo test` / `cargo clippy`。
2. **路径触发的轻量真实 CI（独立 workflow，先 advisory）**：
   - 新建独立 workflow（如 `.github/workflows/parser-formal-f6.yml`），仅在 `formal/parser/f6_angle_groups/**`、`crates/lang-frontend/src/parser/engine/recovery.rs` 或 `crates/lang-frontend/src/parser/engine/recovery/ordinary_groups.rs` 发生变化时触发，对无关 PR 耗时为 **0**。
   - **Lean 4 轨**：因零 Mathlib 依赖且仅 ~200–300 行纯归纳证明，缓存固定版本工具链后单次 `lake build` 仅需数秒，负责验证 `∀ n ≥ 0` 的无限长算法定理（P1–P4）。
   - **Kani 轨**：固定有界长度（如 `n ≤ 6` 或 `n ≤ 8`），直接对生产 Rust 函数做符号模型检验，**语义级捕获生产实现漂移**（注释与 `rustfmt` 不误报，逻辑改动即真实验证无 panic、无越界与等价性）。
   - 先以 **advisory** 运行，待双轨工具链缓存与运行时间稳定后，再按 F5 升级门槛评估是否升为 path-filtered required。

## 4. 已确认决策与下一步实施切片

本设计已与维护者确认以下 3 项方向，后续直接进入独立 F6 实施 Spec（按 `main` 最新库存分配编号）：

1. **首片范围**：已确认 **候选 A（`angle_group_closers` 8 状态 DP ↔ 前向 `OrdinaryGroups` 等价性）**。
2. **工具路线**：已确认 **Lean 4（零 Mathlib 无限长定理）+ Kani（有界生产 Rust 符号检验）双轨并行**。
3. **CI 策略**：不采用源码文本哈希门禁；采用 **路径触发的独立轻量 CI workflow** 直接运行双轨验证（先 advisory，对无关 PR 零开销）。

## 5. 实施收口账本（64 片全量归档）

截至 `main@e428bc5d`（PR #477 [F6 Lean 4 作业](https://github.com/Halckon/Koven/actions/runs/45797758634/job/139832703151) 与 [F6 Kani 作业](https://github.com/Halckon/Koven/actions/runs/45797758634/job/139832703749)，以及 PR #483、PR #486、PR #490、PR #491、PR #496 与 PR #499 连续扩展至 `main@e428bc5d`），全部 **26 个高价值纯解析内核切片（共 162 条 Lean 4 机器检查模型定理 + 71 条 Kani 直接 Rust harness）** 已完成实现、接入 [.github/workflows/parser-formal-f6.yml](../../../.github/workflows/parser-formal-f6.yml) 并验收归档。其中 92 条定理为 `proved (model, unbounded)`、8 条为 `proved (model, complete finite lattice)`（Slice 6 `SPEC-0508`）、62 条为 `proved (model, complete finite domain)`（Slice 12–26 有限枚举/布尔定理）；Kani 轨道保持 `validated (bounded Rust)`，二者均不升级为全输入生产 G4：

| 切片 | 归档 Spec | 证明对象 | Lean 4 定理数（证据等级） | Kani Harness 数 |
|---|---|---|---|---|
| Slice 1 | [SPEC-0490](../../archive/specs/0490-f6-angle-group-machine-proof.md) | `angle_group_closers` 8 状态反向 DP ↔ `OrdinaryGroups` | 4 (`unbounded`) | 6 |
| Slice 2 | [SPEC-0492](../../archive/specs/0492-f6-ordinary-groups-machine-proof.md) | `OrdinaryGroups` 栈计数与 `confirmed_closer` 单调性 | 14 (`unbounded`) | 4 |
| Slice 3 | [SPEC-0498](../../archive/specs/0498-f6-group-owners-machine-proof.md) | `GroupOwners` 词法深度与 `terminal_owner_events` 栈平衡 | 5 (`unbounded`) | 1 |
| Slice 4 | [SPEC-0499](../../archive/specs/0499-f6-adjacent-poison-machine-proof.md) | `ElsePoisonTail` 缓存可靠与同行花括号保留 | 4 (`unbounded`) | 1 |
| Slice 5 | [SPEC-0500](../../archive/specs/0500-f6-pratt-precedence-machine-proof.md) | Pratt 运算符优先级、结合律与非结合链检出 | 8 (`unbounded`) | 2 |
| Slice 6 | [SPEC-0508](../../archive/specs/0508-f6-stops-lattice-machine-proof.md) | `Stops` / `TypeStops` / `DeclarationStops` 边界传播格 | 8 (`complete finite lattice`) | 2 |
| Slice 7 | [SPEC-0509](../../archive/specs/0509-f6-lambda-trial-machine-proof.md) | `LambdaHeaderIndex` 单遍流式 DFA 等价性与线性步数 | 5 (`unbounded`) | 2 |
| Slice 8 | [SPEC-0505](../../archive/specs/0505-f6-lexeme-stream-machine-proof.md) | `validate_lexemes` 词法流连续划分与严格单调性 | 5 (`unbounded`) | 2 |
| Slice 9 | [SPEC-0506](../../archive/specs/0506-f6-diagnostic-anchor-machine-proof.md) | `diagnostic_anchor_prefix` 前缀和单调与区间查询 | 5 (`unbounded`) | 2 |
| Slice 10 | [SPEC-0507](../../archive/specs/0507-f6-strict-call-trial-machine-proof.md) | `StrictCallTrialIndex` 索引、反向 DP 与递归预算 | 6 (`unbounded`) | 2 |
| Slice 11 | [SPEC-0510](../../archive/specs/0510-f6-lexical-owner-events-machine-proof.md) | `LexicalRecoveryIndex` 词法 owner 栈与 `verified_events` 构造 | 11 (`unbounded`) | 2 |
| Slice 12 | [SPEC-0512](../../archive/specs/0512-f6-when-boundary-machine-proof.md) | `WhenEntryBody` / `SelectorScanState` 换行新选择器与 `if`/`else` 平衡 | 6 `unbounded` + 1 `finite domain` | 3 |
| Slice 13 | [SPEC-0513](../../archive/specs/0513-f6-supertypes-boundary-machine-proof.md) | `supertypes` 委托边界、`deinit` 后缀决策与 Lambda 尾扫描 | 2 `unbounded` + 4 `finite domain` | 3 |
| Slice 14 | [SPEC-0514](../../archive/specs/0514-f6-block-boundary-machine-proof.md) | `block` 块语句分隔符、换行边界、显式 `block {` 与缺失块根扫描 | 2 `unbounded` + 5 `finite domain` | 3 |
| Slice 15 | [SPEC-0515](../../archive/specs/0515-f6-postfix-boundary-machine-proof.md) | `postfix` 后缀起始、带类型调用延续、实参边界与 callee 尾逆向扫描 | 2 `unbounded` + 5 `finite domain` | 3 |
| Slice 16 | [SPEC-0516](../../archive/specs/0516-f6-file-modifiers-machine-proof.md) | `file` 声明修饰符顺序状态机与文件头/顶层分隔符 | 2 `unbounded` + 5 `finite domain` | 3 |
| Slice 17 | [SPEC-0517](../../archive/specs/0517-f6-destructuring-machine-proof.md) | `destructuring` 局部解构起始、绑定循环防重报状态机与边界初始化器守卫 | 1 `unbounded` + 5 `finite domain` | 3 |
| Slice 18 | [SPEC-0518](../../archive/specs/0518-f6-type-ref-machine-proof.md) | `type_ref` 函数类型起始、扩展接收者点号停止、`proven_type_closer` 与字符串毒化扫描 | 4 `unbounded` + 2 `finite domain` | 3 |
| Slice 19 | [SPEC-0519](../../archive/specs/0519-f6-lambda-body-machine-proof.md) | `lambda` 块体循环分派、共享分号跳过、缺失闭合与 `const val` 守卫 | 2 `unbounded` + 4 `finite domain` | 3 |
| Slice 20 | [SPEC-0520](../../archive/specs/0520-f6-borrow-result-and-head-machine-proof.md) | `borrow_result` 显式返回来源/局部借用与 `declaration_head` 扩展接收者前瞻 | 5 `finite domain` | 3 |
| Slice 21 | [SPEC-0521](../../archive/specs/0521-f6-declaration-machine-proof.md) | `declaration` 常量恢复、函数返回分派、参数模式前瞻与值参数守卫 | 5 `finite domain` | 3 |
| Slice 22 | [SPEC-0522](../../archive/specs/0522-f6-operator-machine-proof.md) | `operator` 非法相邻运算符、表达式/类型起始、毒化层级与 35 个中缀规则 | 5 `finite domain` | 3 |
| Slice 23 | [SPEC-0523](../../archive/specs/0523-f6-expression-machine-proof.md) | `expression` 前缀运算符、`when` 条件分派、`return` 守卫、分组尾与字符串闭合 | 5 `finite domain` | 3 |
| Slice 24 | [SPEC-0524](../../archive/specs/0524-f6-class-machine-proof.md) | `class` 分类器策略、成员上下文规则、名称/枚举边界与非法前缀 | 5 `finite domain` | 3 |
| Slice 25 | [SPEC-0525](../../archive/specs/0525-f6-core-machine-proof.md) | `core` 递归深度守卫、逆向有效词法扫描与上下文传播 | 3 `unbounded` + 2 `finite domain` | 3 |
| Slice 26 | [SPEC-0526](../../archive/specs/0526-f6-boundary-machine-proof.md) | `boundary` 起始集层级、`NameContext` 停止一致性、修饰符最小偏移与恢复映射 | 1 `unbounded` + 4 `finite domain` | 3 |
| Slice 27 | [SPEC-0529](../../archive/specs/0529-f6-when-compound-machine-proof.md) | `when_boundary/compound` 复合选择器栈扫描、分组延续与元素动作 | 6（见 Spec 验收账本） | 3 |
| Slice 28 | [SPEC-0530](../../archive/specs/0530-f6-declaration-recovery-machine-proof.md) | `recovery` 声明主恢复循环与 `trial/recovery` 类型列表闭合 | 6（见 Spec 验收账本） | 3 |
| Slice 29 | [SPEC-0531](../../archive/specs/0531-f6-lexer-modes-machine-proof.md) | `lexer` 模式栈、插值花括号深度、转义分类与字符字面量闭合 | 6（见 Spec 验收账本） | 3 |
| Slice 30 | [SPEC-0532](../../archive/specs/0532-f6-lexer-numeric-words-machine-proof.md) | `lexer/numeric_and_words` 数字下划线状态机、数值后缀、标识符字节与最长匹配符号/词表 | 6（见 Spec 验收账本） | 3 |
| Slice 31 | [SPEC-0533](../../archive/specs/0533-f6-source-index-machine-proof.md) | `source` 行索引、换行查询、列检查点与 UTF-16 偏移 | 6（见 Spec 验收账本） | 3 |
| Slice 32 | [SPEC-0534](../../archive/specs/0534-f6-formatting-machine-proof.md) | `formatting` 保守格式化分隔符栈、缩进与水平空白规则 | 6（见 Spec 验收账本） | 3 |
| Slice 33 | [SPEC-0535](../../archive/specs/0535-f6-diagnostic-machine-proof.md) | `diagnostic` 错误码解析、单行文本校验、目录去重与排序秩 | 6（见 Spec 验收账本） | 3 |
| Slice 34 | [SPEC-0536](../../archive/specs/0536-f6-name-resolution-machine-proof.md) | `name_resolution` 作用域链、插入重载与引用优先级 | 6（见 Spec 验收账本） | 3 |
| Slice 35 | [SPEC-0537](../../archive/specs/0537-f6-argument-mapping-machine-proof.md) | `type_checking/argument_mapping` 实参映射与参数模式兼容性 | 6（见 Spec 验收账本） | 3 |
| Slice 36 | [SPEC-0538](../../archive/specs/0538-f6-literal-value-machine-proof.md) | `type_checking/literal_value` 整数字面量幅值解码 | 6（见 Spec 验收账本） | 3 |
| Slice 37 | [SPEC-0539](../../archive/specs/0539-f6-capture-rules-machine-proof.md) | `ownership_checking/capture_rules` 闭包捕获作用域、源码包含与传递能力半格 | 6（见 Spec 验收账本） | 3 |
| Slice 38 | [SPEC-0540](../../archive/specs/0540-f6-integer-range-machine-proof.md) | `type_checking/integer_range` 整数内建与范围运算派发 | 6（见 Spec 验收账本） | 3 |
| Slice 39 | [SPEC-0541](../../archive/specs/0541-f6-constant-value-machine-proof.md) | `type_checking/constant_value` 常量整数运算与字符串长度不变量 | 6（见 Spec 验收账本） | 3 |
| Slice 40 | [SPEC-0542](../../archive/specs/0542-f6-place-overlap-machine-proof.md) | `ownership_checking/place_overlap` 逻辑 Place 重叠与元素索引别名 | 6（见 Spec 验收账本） | 3 |
| Slice 41 | [SPEC-0543](../../archive/specs/0543-f6-borrow-return-machine-proof.md) | `type_checking/borrow_result` 借用返回来源与文本存储原语签名 | 6（见 Spec 验收账本） | 3 |
| Slice 42 | [SPEC-0544](../../archive/specs/0544-f6-loan-conflict-machine-proof.md) | `ownership_checking/loan_conflict` 借用冲突矩阵与访问降级 | 6（见 Spec 验收账本） | 3 |
| Slice 43 | [SPEC-0545](../../archive/specs/0545-f6-expression-use-machine-proof.md) | `type_checking/expression_use` 表达式语境与 `inout` 存储解包 | 6（见 Spec 验收账本） | 3 |
| Slice 44 | [SPEC-0546](../../archive/specs/0546-f6-source-authority-machine-proof.md) | `type_checking/source_authority`、`rc` 与 `string` 来源授权与内建所有权模式 | 6（见 Spec 验收账本） | 3 |
| Slice 45 | [SPEC-0547](../../archive/specs/0547-f6-flow-effects-machine-proof.md) | `type_checking/flow_effects` 布尔抽象代数、反向需求与流版本恢复 | 6（见 Spec 验收账本） | 3 |
| Slice 46 | [SPEC-0548](../../archive/specs/0548-f6-nullable-when-machine-proof.md) | `type_checking/nullable_when` 与 `control_body` 域互斥与尾表达式解包 | 6（见 Spec 验收账本） | 3 |
| Slice 47 | [SPEC-0549](../../archive/specs/0549-f6-when-prefix-jumps-machine-proof.md) | `type_checking/flow_effects`（`when_prefix` 与 `syntactic_jumps`）前缀扫描与语法必停 | 6（见 Spec 验收账本） | 3 |
| Slice 48 | [SPEC-0550](../../archive/specs/0550-f6-result-source-machine-proof.md) | `type_checking/result_source` 与 `declaration_frontier` 载体来源准入与声明前沿 | 6（见 Spec 验收账本） | 3 |
| Slice 49 | [SPEC-0551](../../archive/specs/0551-f6-handoff-gate-machine-proof.md) | `ownership_checking/handoff` 与 `const_handoff` 交接身份门 | 6（见 Spec 验收账本） | 3 |
| Slice 50 | [SPEC-0552](../../archive/specs/0552-f6-constant-graph-machine-proof.md) | `type_checking/constant_graph` SCC 循环过滤与短路自环检测 | 6（见 Spec 验收账本） | 3 |
| Slice 51 | [SPEC-0553](../../archive/specs/0553-f6-loop-no-carry-machine-proof.md) | `ownership_checking/loop_no_carry` 8 阶段生命周期状态机与锁存 | 6（见 Spec 验收账本） | 3 |
| Slice 52 | [SPEC-0554](../../archive/specs/0554-f6-borrow-last-use-machine-proof.md) | `ownership_checking/borrow_last_use` 借用存活闭包、死绑定划分与直线表达式过滤 | 6（见 Spec 验收账本） | 3 |
| Slice 53 | [SPEC-0555](../../archive/specs/0555-f6-element-index-machine-proof.md) | `ownership_checking/element_index` 有符号 `i128` 索引折叠与溢出拒绝 | 6（见 Spec 验收账本） | 3 |
| Slice 54 | [SPEC-0556](../../archive/specs/0556-f6-extension-binding-machine-proof.md) | `type_checking/range_extension` 与 `text_extension` 宿主授权绑定与文本签名矩阵 | 6（见 Spec 验收账本） | 3 |
| Slice 55 | [SPEC-0557](../../archive/specs/0557-f6-final-admission-machine-proof.md) | `type_checking/final_admission` 与 `check_ownership` 入口身份门及阻断错误扫描 | 6（见 Spec 验收账本） | 3 |
| Slice 56 | [SPEC-0558](../../archive/specs/0558-f6-display-completion-machine-proof.md) | `analysis/unit_display_completion` 隐式 Display 补全身份门、资格门与调用派发过滤 | 6（见 Spec 验收账本） | 3 |
| Slice 57 | [SPEC-0559](../../archive/specs/0559-f6-range-type-uses-machine-proof.md) | `type_checking/range_type_uses` N1a 使用位置门禁与短路求值 | 6（见 Spec 验收账本） | 3 |
| Slice 58 | [SPEC-0560](../../archive/specs/0560-f6-unit-recovery-machine-proof.md) | `analysis/unit_recovery` 与 `unit_basic_ownership` 恢复分流及短路门禁 | 6（见 Spec 验收账本） | 3 |
| Slice 59 | [SPEC-0561](../../archive/specs/0561-f6-canonical-table-machine-proof.md) | `type_checking/canonical` 规范化类型表槽位规划、后缀截断计数与索引边界 | 6（见 Spec 验收账本） | 3 |
| Slice 60 | [SPEC-0562](../../archive/specs/0562-f6-cleanup-condition-machine-proof.md) | `ownership_checking/cleanup_condition` 多路决策 DAG 代数化简、均匀折叠与分支边界 | 6（见 Spec 验收账本） | 3 |
| Slice 61 | [SPEC-0563](../../archive/specs/0563-f6-callable-provenance-machine-proof.md) | `ownership_checking/callable_provenance/graph` 平坦来源半格、高度界与均匀合并折叠 | 6（见 Spec 验收账本） | 3 |
| Slice 62 | [SPEC-0564](../../archive/specs/0564-f6-constant-evaluation-machine-proof.md) | `type_checking/constant_evaluation` 逻辑二元短路、负整数字面量直通与求值步进分流 | 6（见 Spec 验收账本） | 3 |
| Slice 63 | [SPEC-0565](../../archive/specs/0565-f6-map-iteration-machine-proof.md) | `type_checking/map_iteration` 与 `map_iteration_validation` 构造器双射、来源一致性及分量校验 | 6（见 Spec 验收账本） | 3 |
| Slice 64 | [SPEC-0566](../../archive/specs/0566-f6-declaration-index-machine-proof.md) | `declaration_index` 顶层普通函数准入、函数形态投影与签名终点短路解析 | 6（见 Spec 验收账本） | 3 |

> **轨道 A 后续扩展（Slice 27–64，`SPEC-0529`–`SPEC-0566`）**：在既有 26 片（162 条 Lean 4 定理 / 71 个 Kani harness）基础上新增 38 片前端纯算法内核（228 条 Lean 4 模型定理 / 114 个 Kani harness），累计达到 **64 片 / 390 条 Lean 4 模型定理 / 185 个 Kani harness**；其中 `SPEC-0529`–`0561` 已随既有 F6 PR 合入 `main`，`SPEC-0562`–`0566` 随 PR #511 验收并同批归档。各切片精确的 `unbounded` / `complete finite domain` 分类与 `#print axioms` 实测见对应归档 Spec 正文；双轨证据仍不宣称全输入生产 G4。

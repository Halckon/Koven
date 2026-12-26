# SPEC-1381: 只读 `borrow var` 游标

> **性质**：变更合同 · **状态**：done · **读取时机**：核对只读游标的范围、边界或验收时 · **唯一真源**：本 Spec 的一次交付范围；语义以 Guide 为准

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | `KOV-P3-1381` |
| 所属 Phase | Phase 1（语法）、Phase 2（类型）、Phase 3（所有权）、Phase 4/5（native） |
| 语言规范 | 现行 [Guide v0.101](../../guide/README.md) |
| 批准依据 | 用户 2026-12-25 裁定 S7 放入 v1、单独成批并修改 Guide，语义按 §3 执行；Q-C2(a)、Q-C3、Q-C4 见[未定义表面裁定](../../proposals/v1-undefined-surfaces.md#9-裁定结果2026-12-14) |
| 前置 Spec | 无 |
| 前置 ADR | 无 |
| 关联 ADR | [ADR-0029](../../adr/accepted/0029-ordinary-borrow-result-continuation.md)、[ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |
| 阻塞项 | 无 |
| 影响范围 | `lang-frontend`、`lang-frontend-kernel`、`lang-codegen`、`lang-lsp`、`editors` |
| 语言语义变更 | 是（新增局部声明形式），随 Guide v0.101 启用 |

## 1. Goal

完成后，只读函数能用一个可换绑的共享借用局部遍历链表或树，不克隆节点、不取得所有权，
并在 AArch64 macOS 与 x86_64 Linux 上原生运行；会使游标或其旧别名悬空的写入、移动和独占借用
在 Phase 3 被拒绝。

## 2. 背景

Guide v0.100 及之前禁止 `borrow var`，所以借用式遍历目前只能写成递归。2026-12-10 的评审曾建议冻结前暂缓，
该建议由 2026-12-25 的裁定取代。规则取自
[§3.4](../../proposals/v1-undefined-surfaces.md#34-只读-borrow-var-游标s7)，否定验收取自
[试金石二](../../proposals/data-structure-concurrency-litmus.md#2-试金石二迭代式链表遍历验证-g4--l2-r26)。

```kotlin
class ListNode(val value: Int, var next: ListNode?)
class SinglyLinkedList(var head: ListNode?)

fun sumList(list: SinglyLinkedList): Long {
    var total = 0L
    borrow var cur: ListNode? = list.head
    while (true) {
        if (cur == null) {
            break
        }
        borrow val node = cur
        total = total + node.value.toLong()
        cur = node.next
    }
    return total
}
```

试金石二原稿写作 `val node = cur`。节点是 `MoveOnly`，现行规则对此报 L0133，必须写
`borrow val node = cur`；本 Spec 不放宽普通 `val`。

## 3. 范围与需求

### 3.1 规则

1. 声明 `borrow var x: U = e` 的初始化规则与 `borrow val` 相同：来源须是稳定 place、只读投影或
   已验证的普通借用调用；类型标注可省略。
2. 对 `x` 的普通赋值 `x = e2` 始终是换绑，不写入被借用的存储，`U : Copyable` 时也一样。
   `e2` 与初始化使用同一组来源规则。复合赋值 `x += e` 报 L0134。
3. **单根**：初始化和每次换绑的来源归一后必须是同一个根 owner、非 owning 参数或 receiver。
   不同根报 L0162，label 指向声明处的来源。
4. **整根冻结**：游标存活期间，对该根任一部分的写入、独占借用、移动和析构都冲突（L0135）。
   经由旧值取得的来源（`cur.next`、`node.next`）归一到同一个根。
5. **换绑次序**：先求值右侧并建立新 loan，再结束旧 loan。右侧求值期间旧 loan 有效，所以
   `cur = next(cur, bump(&list))` 报 L0135。换绑本身算一次使用。
6. 换绑前由旧值建立的 `borrow val` 持有自己的同根 loan，换绑后仍可使用；根在它结束前保持冻结。
7. **回边**：来源取并集，由单根规则保证仍是同一根。循环外声明的游标可以跨回边；循环体内声明的
   游标每轮新建并在本轮退出边上结束。
8. **结束点**：游标在最后一次使用之后结束；最后一次使用位于循环内而声明在循环外时，在该循环
   语句之后结束。零次执行、`break`、`continue`、`return` 各在真实退出边上结束。不能证明时持有到
   词法作用域退出。
9. 绑定槽没有可取的地址：`&cur`、`replace(&cur, e)`、`swap` 实参均报 L0134。
10. nullable 存储可以被借用。payload 为 null 时 loan 仍存在，根仍冻结。窄化事实按 `var` 处理：
    换绑清除旧事实，循环头清除可能被换绑的事实。

规则 4 是裁定原文“根在游标存活期间保持共享冻结”的直接结果，比 `borrow val` 严格：
`borrow val c = list.head` 存活时可以写不相交的 `list.count`，游标存活时不可以。若按字段记录，
换绑会改变受保护的字段集合，合流必须计算字段并集；只保留一侧会漏掉冲突。以后放宽为字段并集是
兼容的，v1 先取整根。

### 3.2 Guide 增量

已随 Guide v0.101 启用，正文以 [Guide 10「只读游标」](../../guide/10-ownership-borrowing-drop.md#只读游标)为准；
01、05、06、07、12、14 页做相应列举与语法同步。授权、快照与摘要见
[启用账本](../../archive/migrations/v0.101-enablement.md)。

### 3.3 诊断

不新增诊断码。

| 场景 | 码 | primary |
|---|---|---|
| 换绑到不同根 | L0162 | 右侧来源 |
| 右侧是 `null`、临时值，或需要非空到可空转换 | L0162 | 右侧表达式 |
| 右侧是 `if`/`when`，或 Guide 10「只读游标」末段的其他来源 | L0164 | 未支持的表达式 |
| 根被写入、独占借用、移动 | L0135 | 冲突访问，label 指向游标当前声明 |
| 经游标写字段（`cur.next = e`） | L0135 | 赋值目标，与 `borrow val` 相同 |
| `&cur`、复合赋值 | L0134 | 目标 |
| 右侧或声明来源已移出 | L0131 | 来源 |
| 以 owned 方式消费 `MoveOnly` 游标 | L0133 | 使用处 |
| 作为借用结果返回 | L0162 | 返回表达式 |
| 被闭包捕获 | L0164；`move` 闭包另有 L0138 | 捕获使用 |

后三类已用 `borrow val` 在 v0.100 编译器上实测（§10）。§3.4 原文把返回和捕获写作 L0163，处理见 §9。

## 4. 非目标

- 可写游标、`inout var`、游标存活期间修改根的不相交字段。
- 多来源游标、`if`/`when` 表达式来源、游标作字段、返回值或被捕获。
- `for` binding、`View<T>`、函数值作来源；循环中先结束再换到新来源的完整 NLL。
- 新 ABI、新诊断码、新关键字。

## 5. 验收标准

阶段一（离线内核）：

- [x] 离线内核覆盖 §3.1 规则 3–8 与 10，正反例见 §10
- [x] 有界穷举与独立的具体语义对照，无悬空接受，且能发现去掉单根或别名 loan 的变异

实施阶段：

- [x] compile-pass：`sumList`、`while (cur != null)`、树的单侧下降、`this` 与 `Inout` receiver 来源、零次执行、
      嵌套循环、循环体内声明、遍历后修改根
- [x] compile-fail：§3.3 每行至少一例，核对码与 `Span`；试金石二两项否定用例分列：
      换绑后旧别名仍在使用时修改根（L0135）、绑定槽取址（L0134）
- [x] 影子对照：以上函数在内核与前端的判定一致，静默丢失为 0；receiver 根报告范围外
- [x] native（AArch64 macOS）：空链表、一到四个节点、提前 `break`/`return`、资源节点恰好析构一次
- [ ] native（x86_64 Linux）：由 PR 的 CI 验收
- [x] SSA verifier 负控：不同根的重新归根、父 loan 先于子 loan 结束均被拒绝（手工 SSA，见 §10）
- [x] Formatter 往返、独立参考差分、TextMate、LSP hover
- [x] Architecture 与路线图 S7 同步
- [x] 表面语法增量门禁按 §6.1 复核并放行

## 6. 技术方案与边界

### 6.1 表面语法增量门禁

复核结论（2026-12-25，随 Guide v0.101 启用）：放行。产生式与冲突结论在合入后的基线上重跑，结果不变。

1. **受影响入口与规则 ID**：只影响 `parse_block` 与 lambda body 的 block element；`parse_file`、`parse_declaration`、
   `parse_expression` 不变。规则归属 Guide 05 `local_borrow`，语义归属 Guide 10。
2. **纯 CFG 与冲突变化**：GNU Bison 2.3 的最小 block 文法中，基线和加入 `BORROW VAR` 的版本都是 0 冲突。
   输入在 `.local-artifacts/f5-borrow-var/`（不入库），SHA-256：`base.y`
   `97a29763debb66a12614d12b5b571a8e9040daa94ee105f000947a0f13312830`，`cand.y`
   `9c9b6b7c96eb97bfa9e413ca25b06acfa6436c8b21d0edcbd3d51fb5051adcc3`。命令：`/usr/bin/bison -v <file>.y`。
3. **软关键字、词法与换行影响**：词法不变。`is_borrow_local_start_tail` 此前已把 `borrow` 后跟 `var` 识别为局部借用
   起点，用于报 L0162；本次只改变识别后的分支，前瞻、换行与恢复边界不变。`borrow(x)`、`val borrow = 1`
   不受影响。
4. **恢复边界与资源合同影响（R1–R5）**：沿用 `parse_local_variable_declaration`，不新增前瞻、递归或扫描。
5. **正反例与边界见证矩阵**：接受有无标注、换行初始化、`;` 分隔、lambda body；拒绝 `borrow? var`、`inout var`、缺初始化、
   顶层与成员位置。
6. **下游同步范围**：Formatter、参考差分、TextMate 随实施同步。Tree-sitter 目前没有 `borrow val` 局部声明规则，
   `borrow var` 登记为同一项已知漂移，不在本次补齐。

### 6.2 内核模型

现有 `BorrowOpen`/`BorrowUse`/`BorrowClose` 不能表达循环中的换绑。开启点必须唯一，所以不能重复开启同一
编号；若每次换绑使用新编号，循环头合流后这些编号只是可能持有，不能关闭。只用一次整段持有表示游标时，
内核看不到换绑来源，不同根会被静默接受。因此新增一个操作：

- `Op::BorrowRebind { borrow, source }`：游标须以整根共享开启且确定持有，`source` 已折算到根。
  来源不可用报 `LOAN_UNAVAILABLE`，与独占持有重叠报 `LOAN_CONFLICT`，不同根报 `BORROW_ROOT`。
- 新旧 loan 同根同范围，所以“先建新、后结束旧”等于持有不间断，操作不改变持有表。
- 按字段或独占开启的编号被换绑时，输入无效，不作语言结论。

`BORROW_ROOT` 在前端影子对照中映射到 L0162。

### 6.3 前端现状与接入点

- `VariableKind` 需要独立的 `BorrowVar(Span)`。若复用 `Var`，两套 `is_mutable_place` 都会放行 `&cur`；若复用
  `BorrowVal`，约 40 处现有识别器会把可换绑的局部当作不变来源。
- `flow.rs::merge_state` 只保留两侧来源相等的 `borrow_bindings`。游标统一记录整根来源后，换绑前后相等，
  循环头不需要固定点。若记录字段路径，合流会丢掉绑定，之后的根写入不再冲突。这是必须用整根的实现理由。
- `StraightLineBorrowUses` 遇到 `while`/`loop` 即放弃整块，借用持有到作用域退出。实测在循环后改写同一字段报
  L0135。规则 8 需要新的“循环语句后”结束点。
- 赋值检查先看 `is_mutable_place`。游标换绑必须在它之前分流，否则报 L0134。

### 6.4 codegen 现状与主要难点

- 细化层的 `Slot` 是可多次定义的局部变量，块参数由 SSA 构造生成；校验器的 `LoanFlowAliases` 已计算 loan
  块参数的来源并集。游标可以用一个 shared loan slot 表示，不需要新的栈槽或 PHI 机制。
- 难点是父子 loan：`cur.next` 由 `SharedHeapFieldLoan` 从旧 `cur` 派生，旧 loan 是新 loan 的父级，校验器禁止
  父级先结束，循环中会形成无界的父链。
- 现有操作组合不能表达：不结束旧链，回边报 `ActiveLoanAtExit`；先结束旧链，报 `LoanDependencyActive`；
  再加一层 `SharedReborrow` 仍以旧链为父级。允许父级先结束属于放宽现有校验，不采用。
- 方案：游标声明时建立覆盖整个存活期的根 loan；每次换绑执行
  `SharedLoanRebase { root, source }`，再由子到父结束旧链。规则：
  - `root` 与 `source` 都是活跃的共享 loan，结果类型与 `source` 相同；`Inout` 根先做 `SharedReborrow`。
  - `root` 须有唯一来源；`source` 的全部来源（含分支与回边并集）都要沿父级到达它，途中只允许
    `SharedReborrow`、`SharedFieldLoan`、`SharedHeapFieldLoan`、可空 loan 的非空视图和归根结果。借用调用、`Rc` payload、
    容器元素与捕获引用保守拒绝。
  - 结果的父级是 `root`，所以 `root` 不能先结束；根保持活跃，所以对真实 owner 的写入、移动和析构
    照常冲突。别名根仍取自 `source`，供闭包逃逸等只看别名的分析使用。
  - LLVM 层是指针恒等。
- 来源经普通借用调用时不能归根，见 §6.5。
- 它的可靠性依赖规则 4：根冻结期间，从根可达的节点既不释放也不移动。
- 只接 refine 主路线。旧 `unit_lower` 与既有收据识别器遇到 `BorrowVar` 一律不匹配，不扩展它们。

### 6.5 实现结果与显式边界

实现事实见 [Architecture](../../architecture/readonly-borrow-cursors.md)。前端接受、但 codegen 仍报 `UnsupportedNode` 的形状：

- 来源是借用调用：`borrow var cur = next(node)`、`cur = next(cur)`。
- 换绑时仍有不能归根的借用依赖游标：`borrow val rest = next(cur)` 之后还要用 `rest`，或外层 `for` 的来源取自游标。
- 自有局部或 `Inout` 根上的两个游标互相换绑（`a = b`、`a = b.next`）：它们各有自己的根 loan。共享形参与只读 receiver 上可以。
- 换绑所在的调用实参里仍有未结束的借用。
- 函数内另有纯 `borrow val` 派生链（如 `borrow val a = list.head; borrow val b = a.next`）或 `borrow val a = head` 等
  旧预检不接受的绑定时，整个函数仍按原有边界拒绝。由游标取得的 `borrow val` 不受影响。

前端的保守处：

- 作用域内出现 lambda 时，游标持有到作用域退出，不在最后一次使用后结束。
- 只声明 `borrow val` 的作用域仍用原结束点规则，循环之后改根继续报 L0135。
- 不同根且来源已移出的换绑，前端报 L0131 指向所读名称，内核报在整个来源上；判定一致，区间不同。
- 旧单文件检查器只作测试见证，不接换绑，对游标赋值报 L0134。

顺带修正：借用局部声明在两个 `break` 之间时，它的 loan 曾在跳出边合流后泄漏到循环之后，把合法的改根误报为 L0135；
`borrow val` 同样受益。借自既有存储的 `borrow val` 现在也能判空后读取。

## 7. 实施计划

1. [x] 内核 `BorrowRebind` 与离线验证 → 验证：§10
2. [x] Guide 增量评审并启用 → 验证：`check_docs.py`、启用账本、§6.1 门禁放行
3. [x] Phase 1 → 验证：parser、formatting、参考差分的窄过滤
   - `parser/syntax.rs` 加 `BorrowVar(Span)`；`parser/engine/borrow_result.rs` 按 `var` 分流，保留
     `borrow?` 与 `inout` 的 L0162
   - `formatting.rs`、`tests/formatting/full_projector.rs`、`tests/parser_tree_sitter_diff.rs`、
     `tests/parser_f3e_file_diff.rs` 增加分支；改写 `tests/parser_borrow_result.rs` 中的 `borrow var` 拒绝用例
4. [x] Phase 2 → 验证：类型与窄化的窄过滤
   - `type_checking/compilation_unit/bodies/checker.rs` 同时登记 `flow_versions.declare_mutable` 与
     `lexical_borrow_bindings`；该文件 971 行，新增逻辑放子模块
   - `bodies/checker/assignment.rs` 以声明类型为目标检查右侧、拒绝复合赋值和需要 nullable 包装的右侧，并发布
     换绑描述；`while_flow.rs` 核对换绑进入循环写集合；`checker/{item,assignment,flow}.rs` 同步单文件入口
5. [x] Phase 3 声明与换绑 → 验证：§3.3 正反例
   - 新建 `ownership_checking/compilation_unit/dataflow/borrow_cursor.rs`：复用 `canonical_borrow_place` 归一到
     整根，建立 `Place` 或 `This` 根 loan，换绑时检查同根并发布
     `BorrowRebindFact { binding, assignment, value, source_loan }`
   - `assignment.rs` 在 `is_mutable_place` 之前分流；`traversal.rs`、`traversal/non_scope_statement.rs`、
     `loop_spans.rs`、`loop_borrow_source.rs` 接入声明；`checker/{statement,declaration,assignment,borrow_binding}.rs`
     同步单文件入口
   - `drop_planner/binding.rs` 与 `checker/drop_planner/{binding,origins}.rs` 按非拥有绑定处理
6. [x] Phase 3 结束点 → 验证：循环后修改根被接受，循环内修改被拒绝
   - `borrow_last_use.rs` 及其纯内核识别 `while`/`loop`/`for` 整体作为一次使用，发布循环后的
     `BorrowBindingEndFact`；对既有 `borrow val` 只增加可接受的程序，须单列回归
7. [x] 影子投影 → 验证：静默丢失与内核更严均为 0
   - `kernel_projection/{borrow_local,mod,shadow}.rs`；`mod.rs` 已有 995 行，先把新逻辑放入 `borrow_local.rs`
     的子模块
8. [x] SSA → 验证：verifier 正负控与手工 SSA 的可执行验证，见 §10
   - 规则在 `ssa/verify_ownership/loan_rebase.rs`，类型契约在 `ssa/verify_operation/storage.rs`；`aliases.rs`、
     `aliases/provider_lifetime.rs`、`closure.rs`、`field_exchange/closure_escape.rs`、渲染与 LLVM 发射各加分支
9. [x] refine lowering → 验证：SSA 结构测试后跑 native 验收
   - `refine/build/borrow_binding.rs` 建立根 loan 与游标 slot；`refine/build/expression.rs`（1000 行）只加一行分派到
     新的 `refine/build/borrow_cursor.rs`；`while_loop.rs`、`arm_break.rs` 核对退出边；`refine/subset/` 增加准入；
     `provider/borrow_result.rs`（991 行）用独立子模块核对换绑事实
10. [x] LSP 与编辑器 → 验证：窄过滤
    - `lang-lsp/src/ide_features.rs`、`code_actions/{mutability_refactor,top_level_const_actions}.rs`；TextMate 的
      `borrow(?=[ \t]+val\b)` 加 `var`
11. [x] 同步 Architecture、路线图与验收记录 → 验证：文档和实现一致

规模估计为 L。前端约 900–1300 行生产代码，codegen 约 700–1200 行，测试另计。步骤 3–7 可作为一次交付，
步骤 8–9 为第二次；两次之间 codegen 对游标给出结构化“未实现”诊断。步骤 8 的归根规则风险最高，应先用
手工构造的 SSA 单独验证，不通过就停止 lowering。

## 8. 提交计划

| 顺序 | 提交边界 | 建议提交信息 |
|---|---|---|
| 1 | 离线内核、测试与本草案 | `feat(kernel): model readonly borrow var cursors (SPEC-1381)` |
| 2 | Guide 启用与账本 | `docs(guide): enable readonly borrow var cursors (SPEC-1381)` |
| 3 | Phase 1–3、影子对照、编辑器 | `feat(frontend): check readonly borrow var cursors (SPEC-1381)` |
| 4 | SSA 归根与 verifier | `feat(codegen): rebase cursor loans to their root (SPEC-1381)` |
| 5 | refine lowering 与 native 验收 | `feat(codegen): lower readonly borrow var cursors (SPEC-1381)` |

## 9. 未决问题

无阻塞项。以下按此执行，用户可改：

1. **返回和捕获的诊断码与 `borrow val` 一致**：返回 L0162，捕获 L0164，`move` 闭包另有 L0138。§3.4 原文写
   L0163，但 Guide 10 对循环中的借用局部也写明捕获为 L0164。若要统一改成 L0163，应对两种形式一起改并另立 Spec。

## 10. 验证记录

| 验收项 / 命令（目标与过滤器） | 结果（实际测试数） | 未运行原因 / 复用证据 |
|---|---|---|
| `lang-frontend-kernel --test borrow_cursor` | 11 通过 |  |
| `lang-frontend-kernel --test borrow_cursor_soundness` | 2 通过；24 945 个程序中接受 9372、拒绝 15 573，实际悬空 9300，悬空程序无一被接受 | 有界：至多 4 条语句的小语言，不是全语言证明 |
| `--test c03_cleanup_paths`、`--test c03_b05_borrow_cleanup_interaction`（补穷举分支） | 5、4 通过 |  |
| `--test ownership_borrows_and_fields_contract`、`--test borrow_locals`、`--test exclusive_borrow_locals`、`--lib ownership` | 4、15、5、36 通过 |  |
| 内核源码变异 5 项：去掉同根检查、来源可用性、来源的独占冲突、整根开启校验、持有不变 | 均被测试发现 | 每项后还原源码 |
| Kani：`borrows_rebind_keeps_the_hold_and_requires_the_same_available_root`、`borrows_check_sequence_exact_transitions`、`borrows_transfer_open_close_precedence_and_slot_update` | 3 个证明成功 | 其余 harness 未重跑 |
| `cargo clippy -p lang-frontend-kernel --all-targets -D warnings`、`cargo check -p lang-frontend`、`cargo check --tests`（`scripts/loan_kernel/rust`） | 通过 | 未跑测试 |
| `borrow val` 现行诊断（28 个探针，已有的 v0.100 `kovenc check`） | §3.3 后三类、`&`、转换、不相交字段写入、循环后写入均已核对 | 未构建 `lang-cli` |
| `lang-codegen --lib loan_rebase`（归根校验器与可执行用例） | 16 通过 |  |
| 其中 `rebased_cursors_walk_owned_chains_natively`（AArch64 macOS，手工 SSA，`-O0`/`-O2`） | 通过：16 个调用覆盖空链、1–4 节点、`break`/`continue`/提前返回，分配与释放次数相等 | x86_64 Linux 未运行 |
| `lang-codegen --lib` 窄回归（`verify_ownership`、`borrow_return`、`provider_lifetime`、`field_exchange`、`receiver_field_exchange`、`layout_tests`、`loop_borrow`、`closure_escape`、`nullable_string`、`loan_rebase`） | 188 通过 | 之后只改注释与归根测试；`lang-codegen` 其余测试未运行 |
| 归根源码变异 8 项：派生检查、投影白名单、逐块活跃检查、父级登记、别名根来源、世系继承、世系活跃检查、类型契约 | 首轮 5 项被发现；补 2 个用例后其余 3 项也被发现 | 每项后还原源码 |
| `cargo clippy -p lang-codegen --all-targets -D warnings`、`cargo fmt --check -p lang-codegen`、`check_rust_sizes.py` | 通过 |  |
| `lang-frontend --test ownership_borrow_cursor --test ownership_borrow_cursor_shadow --test ownership_loop_borrow_locals`（合入 batch27 后） | 10、3、3 通过 |  |
| `lang-frontend` 的 borrow、shadow、formatting、textmate、parser 相关目标；`--lib` 的 `borrow_`、`kernel_projection`、`loop_` | 1210、236 通过 | 合入 batch27 前运行；合入后只重跑上一行 |
| `lang-codegen --lib` 的 `loan_rebase`、`borrow_`、`loop_borrow`（合入后） | 527 通过，2 项 CI-only 忽略 | 其余测试未运行 |
| 其中 `source_cursors_walk_and_release_chains_natively`（源码经前端与 lowering，计数分配器，释放后填垃圾值） | 通过；插桩实测 `-O0`、`-O2` 均为分配 32、释放 32（手工 SSA 用例均为 61、61） | 插桩只用于核对，未入库 |
| `lang-cli --test borrow_cursor_cli --test loop_borrow_locals_cli`（合入后） | 6、4 通过 | `receiver_borrow_return_cli` 2 通过，合入前运行 |
| `lang-cli --test native_cli` 的 `borrow`、`nullable`、`narrow`、`null_` | 451 通过 | 合入前运行，由 CI 复验 |
| 随机程序与独立解释器对照输出（合入后 300 个） | 287 个逐行一致，13 个报未支持，无误编译 | 探针不入库 |
| 随机程序的 `kovenc check` 与影子对照（合入后 400 个） | 全部接受，分歧 0；49 个 `f` 因需要转换报告范围外 | 探针不入库 |
| `cargo clippy --all-targets -D warnings`（frontend、codegen、cli、lsp，合入后） | 通过 |  |

内核测试与规则的对应：

| 规则 | 测试 |
|---|---|
| 换绑次序、`cur = cur.next` | `the_old_loan_is_live_while_the_rebinding_source_is_evaluated`、`advancing_through_the_old_value_is_accepted_and_the_root_thaws_after_the_last_use` |
| 旧别名换绑后仍持有 | `litmus_an_alias_of_the_old_value_keeps_its_own_loan_after_the_rebinding` |
| 绑定槽没有独占地址 | `litmus_the_binding_slot_has_no_exclusive_address`（以不可变代理槽建模；L0134 的码与 `Span` 仍须由前端用例验收） |
| 回边并集、零次执行、循环内冲突 | `a_loop_walk_joins_its_backedge_sources_at_the_same_root` |
| `break`、`continue`、提前返回 | `break_continue_and_early_return_keep_or_end_the_cursor_on_their_own_edges` |
| nullable 存储 | `a_null_payload_does_not_end_the_loan_of_nullable_storage` |
| 不同根、来源已移出或被独占持有 | `a_different_root_is_rejected_on_every_path_that_rebinds_to_it`、`rebinding_reads_its_source_and_conflicts_with_an_exclusive_hold` |
| 多个游标互不影响 | `two_cursors_hold_the_same_root_independently` |

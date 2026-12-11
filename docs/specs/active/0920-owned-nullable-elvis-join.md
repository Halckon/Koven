# SPEC-0920：具名 owned 可空 MoveOnly 局部的 Elvis 汇合

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护 refine 层具名 owned 可空操作数的 Elvis 准入与汇合 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4 |
| 语言规范 | [Guide 09 Elvis](../../guide/09-nullability-errors.md) |
| 路线图 | N03（顺带解除 T1 验收程序 worker_pipeline 的最后一处缺口） |
| 前置 Spec | 无新增语义前置；沿用既有 refine Elvis 汇合 |

## 目标

原生后端编译并执行左侧为**具名 owned 可空 MoveOnly 操作数**、右侧为同负载类型且正常完成的回退
表达式的 Elvis，例如 `val s = result ?: "missing"` 与 `return result ?: "missing"`。此前这类写法在
refine 准入被拒绝，回落到兼容路径后报 UnsupportedNode；V1 验收程序 worker_pipeline 因此无法原样运行。

## 设计

- 不新增 SSA 操作、所有权规则或兼容路径代码。复用既有 `named_owned_elvis_join`：在左侧 owner 上做
  `NullBranch`，存在边 `NullableTake` 交出负载，缺值边求值回退并由前端已规划的分支出口释放原包装，两边
  `Alias` 到同一结果槽后汇合。构建器原有的入口与出口状态检查（无循环、无待定借用、无活动视图、无临时值，
  缺值边结束后左侧符号已死）全部保留。
- 只放宽 `refine/elvis.rs` 的 `named_owned_parameter_join` 准入：
  - 操作数：原先只允许函数唯一的 owned 形参；现在也允许本函数中先前声明、非形参、非借用结果绑定、
    声明类型就是该可空类型的局部变量（`val` 或 `var`）。
  - 位置：原先只允许单语句 Unit 函数体中的 `val` 初始化；现在允许函数体**顶层**任意一条 `val` 初始化
    或 `return` 值。只看顶层语句，保证外围没有循环、分支或待定借用状态，与构建器的入口检查一致。
  - 回退：原先只允许 `if … else …`；现在允许任意正常完成（falls through）且类型等于负载的表达式。
  - 负载：原先只允许无类型实参的普通 `class`；现在也允许 `String`。仍要求 MoveOnly 且非资源类型。
  - 回退不得读取左侧以外的可空绑定：读取被收窄的可空局部会只在缺值边结束其视图，两条边的活动视图
    不同，构建器无法汇合。
- 构建器入口原先要求没有任何活动视图；现在允许与左侧无关的既有视图（如更早的判空早退收窄）保持活动，
  但不得有涉及左侧符号的视图，且缺值边结束后的活动视图必须与入口完全相同。

## 非目标与已知限制

- 循环体、分支体或 lambda 内的此类 Elvis 仍不准入（报 UnsupportedNode，与改动前一致）。
- 资源类型负载（带 `deinit` 或含资源字段）仍不准入。
- 左侧为调用临时值的 MoveOnly Elvis（如 `pick() ?: "lit"`）与 `Int?` 调用临时值的 Elvis 不在本片。
- 回退读取其他可空绑定（如 `other ?: kept + "!"`，`kept` 已被收窄）不准入，报 UnsupportedNode。

## 验收

- `native_cli nullable_elvis` 新增 4 项（前 3 项单文件与项目入口一致）：
  - owned `String?` 局部（含 `var`）在顶层 `val` 初始化和 `return` 值位置接 String 回退；回退只在缺值时
    求值（`fallback` 只输出一次），Elvis 之前仍可读取左侧；
  - 唯一 owned 形参在非 Unit 函数的 `return` 位置接回退；普通 class 局部在两条边各交付一个 owner；
  - 更早判空早退留下的另一局部的收窄视图在 Elvis 期间保持活动，之后仍可读取；
  - 回退读取另一被收窄局部时以 UnsupportedNode 结构化失败而非 InvalidModel，去掉 Elvis 的同形程序可构建。
- `native_cli channel_native` 的 worker_pipeline 用例改为原样运行原程序，不再改写 Elvis。
- conformance：worker_pipeline 由 `known_unimplemented` 改为 `run_ok`（`expectations.json` 与
  `conformance_catalogs.py` 同步，ORACLE_AUDIT 与 README 由 `--init-expectations` 重新生成）；gate 为
  probes 180/182、programs 10/10、regression 0。conformance 自测中依赖语料状态的断言同步：
  `program_run_ok` 为 10，程序路线图阻塞集合为空，各阶段投影就绪程序为 10，Phase 4 阻塞程序为 0。
- 对照（改动前用与 main 等价的构建）：上述形状均报 UnsupportedNode；改动后各探针在 `leaks` 下 0 泄漏。
  移出后再读取左侧仍由前端报 L0131；资源类型负载与循环内 Elvis 的最终报错仍为 UnsupportedNode。
- 独立复审（新上下文，76 个探针）：发现上述两种由判空早退视图引起的 InvalidModel（先以失败用例复现，
  再分别放宽构建器视图检查、收紧准入）；修复后全部探针无 InvalidModel 或崩溃，可构建者均 0 泄漏，其余为
  前端诊断或 UnsupportedNode。

# SPEC-0964：owned Elvis 作调用实参、在循环体内与读取收窄局部的回退

> **性质**：实现合同与验收账本 · **状态**：in-progress · **读取时机**：维护 refine 层 owned Elvis 汇合的位置准入、边间视图对齐或调用临时值 Elvis 的分支清理时 · **唯一真源**：本有界切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4（Unit → typed SSA Refine） |
| 路线图 | [N03](../../roadmap/by-stage.md#p2-补齐现有-guide-能力) |
| 语言规范 | [Guide 09 Elvis](../../guide/09-nullability-errors.md#elvis-运算符-) |
| 前置 Spec | [SPEC-0920](../../archive/specs/0920-owned-nullable-elvis-join.md)、[SPEC-0921](../../archive/specs/0921-call-temporary-elvis-join.md)、[SPEC-0922](../../archive/specs/0922-nested-owned-elvis-join.md) |
| 语言语义变更 | 否 |

## 问题与根因

下列 Guide 合法程序 `kovenc check` 通过，`kovenc build` 报 `UnsupportedNode`（三者共用同一对 owned Elvis
汇合构建器，所以合为一片）：

1. **Elvis 直接作调用实参**，如 `println(find(0) ?: "missing")`（已知限制页条目 `elvis-call-argument`）。根因：
   位置准入 `top_level_value` 只认 `val` 初始化与 `return` 值。
2. **循环体内的 String / 普通类载荷 Elvis**，如 `while (…) { val s = find(i) ?: "none"; println(s) }`。根因：
   位置准入不进入循环体，构建器入口也要求 `loops` 为空；实际上汇合完全在一轮内，循环只多出循环帧的视图
   标记。
3. **回退读取另一已收窄的可空局部**，如 `kept` 判空早退后 `other ?: kept + "!"` 或 `find(k) ?: kept + "!"`。
   根因分两层：
   - codegen：构建器要求缺值边出口视图等于入口视图。`kept` 的最后一次使用在回退里，前端在缺值边回退内
     析构它（结束其视图），在存在边的分支出口也析构它，两条边出口一致但都不等于入口，于是准入用
     `fallback_reads_other_nullable` 保守拒绝。SPEC-0922 的 `branch_exits_drop_only` 守卫同理。
   - frontend：未选定（selection 为空）的调用临时值 Elvis 走通用规划分支，两条边都没有 `BranchExit` 析构；
     最后一次使用在回退中的绑定在存在边上无人析构，所以 SPEC-0921 用 `fallback_reads_move_only` 拒绝回退
     触碰任何 MoveOnly 绑定。

## 设计

不新增 SSA 操作、所有权规则或 Guide 语义；不触碰共享借用、资源或闭包机制。

- **边间对齐**（`refine/build/expression/elvis.rs`）：两个 owned 构建器改为记录入口状态 `JoinViews`（活动视图、
  外层循环帧的视图标记、已有调用实参借用）；缺值边结束后记录其出口，恢复入口状态再降低存在边，最后要求
  两条边出口一致。去掉 `loops` 为空与 `pending_call_loans` 为空的入口要求；待定调用借用须在两条边都原样保留。
- **位置准入**（新文件 `refine/elvis/position.rs`，由 `refine/elvis.rs` 迁出并扩展）：在原有 block / 语句位置
  `if` / 无 subject `when` 之外，进入 `while`、`for`、`loop` 体；`val` 初始化、`return` 值、表达式语句与表达式
  函数体中的调用，若 Elvis 是其按位置、无标记的实参（可递归嵌套在同样形状的实参调用里），也准入。调用须为
  无 receiver、无类型实参的顶层或外部声明调用；Elvis 之前的实参只能是 Copyable 字面量或名字读取。
- **分支出口准入**（`refine/elvis.rs`）：`branch_exits_drop_only` 换为 `branch_exits_balanced`：在某一边分支
  出口被析构的绑定，必须在另一边分支出口也被析构，或（存在边）在回退里被读取（缺值边在该处结束它）；
  operand 自身与不可能持有视图的绑定照旧豁免。删除 `fallback_reads_other_nullable` 与 `fallback_reads_move_only`。
- **回退为 MoveOnly place 仍拒绝**：未选定 Elvis 的回退在前端按读取规划，`s() ?: loc` 之类会交付前端仍持有的
  owner，新增 `fallback_moves_place` 拒绝回退本身不是临时值的形状。
- **前端分支清理**（`dataflow/elvis.rs`、`dataflow/drop_planner/expression.rs`）：通用 Elvis 规划分支在左侧
  （去括号后）为 MoveOnly 可空调用临时值时，两条边各执行 `drop_branch_exit`，与已选定 Elvis 相同的规则；
  临时值本身仍不规划清理（后端缺值边退役空包装，存在边取出载荷）。

## 非目标与限制

- 带 subject 的 `when`、取值 `if`、lambda 体内，字符串插值片段、方法 / receiver 调用或带非标量前置实参
  （如 `two("a", find(0) ?: "x")`）的调用实参中的 owned Elvis 仍报 UnsupportedNode。
- 左侧调用实参须为标量字面量或名字（SPEC-0921 原限制），如 `find(i + 1) ?: …` 仍不准入，先绑定局部。
- 回退本身是 MoveOnly place（`s() ?: loc`、`s() ?: p`，以及具名路径的 `other ?: kept` 移动收窄局部）仍报
  UnsupportedNode；前者需要前端对未选定 Elvis 回退按消费规划。
- `kovenc check` 接受 `val a = s() ?: loc; println(loc)`（回退按读取），这是前端语义缺口，本片不改。

## 验收

| 验收项 | 定向命令 | 本地结果（macOS） |
|---|---|---|
| 调用实参（外部 / 借用 / own 形参、前置标量实参、嵌套调用、return 与表达式体包裹），双入口 | `cargo test -p lang-cli --test native_cli elvis_value_delivery` | 实现前手动复现 `println(find(0) ?: "missing")` 为 UnsupportedNode；实现后绿 |
| while / 区间与列表 for / loop / 嵌套循环、break 与 continue，双入口 | 同上 | 实现前 while、for 形状均为 UnsupportedNode；实现后绿 |
| 回退读取收窄局部（具名与调用临时值、循环内、调用实参、分支内收窄、读类局部、分支内 return Elvis），双入口 | 同上 | 实现前 SPEC-0920/0921 两个反例测试即此形状（UnsupportedNode）；实现后绿 |
| 仍拒绝的形状结构化失败（subject when、取值 if、lambda、回退移动 place） | `cargo test -p lang-cli --test native_cli nullable_elvis` | 绿（反例测试按放开范围收窄） |
| 探针在 `leaks --atExit` 下 0 泄漏 | scratchpad 探针（不入库） | 全部 0 泄漏 |
| 已知限制页删除 `elvis-call-argument` 后其余条目仍复现 | `python3 scripts/check_known_limitations.py --cli target/debug/kovenc` | 3 条均复现 |
| 受影响 crate 全量 | `cargo test -p lang-frontend`、`cargo test -p lang-codegen` | frontend 4551 通过 0 失败；codegen 4141 通过 0 失败 79 忽略 |
| native_cli 中 elvis / nullable / safe_member / channel 过滤集 | `cargo test -p lang-cli --test native_cli -- elvis nullable safe_member channel` | 5 项 native 程序超 10 秒时限（macOS 首启扫描），逐项单线程重跑全部通过；其余通过 |
| 格式、lint、文档与 conformance 门禁 | `cargo fmt --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`check_docs.py`、`conformance_gate.py` | 全部通过（conformance regression 0） |
| 主干合并候选的双平台 CI | GitHub Actions | 待跑 |

## 复审补充（2026-12-14）

- 新增 `elvis_value_delivery::elvis_evaluates_left_once_and_fallback_only_after_absence`：左侧与回退均为带
  输出标记的调用，逐行断言左侧恰好求值一次、回退只在缺值时且在左侧之后求值，覆盖调用实参（含前置标量
  实参）、普通类载荷、循环体与 return 包裹调用；单文件与项目双入口通过（行为既有正确，此为护栏）。
- 复审未确认双重析构：前端两臂各在自己的分支状态中清理，不是同一路径清理两次。
- 未处理的潜在规模问题：`refine/elvis.rs` 的准入检查对每个 Elvis 扫描 drop 表，再对待清理绑定扫描引用，
  复杂度随函数内 Elvis 数与绑定数相乘增长。本片未改为按控制点索引，也未测编译耗时；如需处理另立切片。

# SPEC-1331：`if` 后的 `else ->` 归外层 `when`

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：实现或核对本项规则时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-GUIDE-1331` |
| 所属 Phase | Phase 1 |
| 语言规范 | 现行 [Guide v0.100](../../guide/README.md)，[Guide 06](../../guide/06-blocks-control-flow.md) |
| 批准依据 | 2026-12-24 用户对三项裁定建议答复「3个问题都按建议来」 |
| 前置 Spec | [SPEC-1330](../../archive/specs/1330-e5-second-layered-review.md) |
| 前置 ADR | 无 |
| 关联 ADR | 无 |
| 阻塞项 | 无 |
| 影响范围 | `lang-frontend`（Parser、格式化）、`lang-lsp` |
| 语言语义变更 | 是，随 Guide v0.100 启用 |

## 1. Goal

`when` 分支体是缺 `else` 的 `if` 时，后面的 `else ->` 成为该 `when` 的 `else` 分支。

## 2. 背景

此前 `else` 总被就近的 `if` 取走，随后在 `->` 处报语法错误，用户只能给分支体加花括号。

## 3. 范围与需求

- `if` 查找自己的 `else` 时，若 `else` 后的下一个有效 token 是 `->`，不消费它。
- `else if`、普通 `else` 与 `when` 之外的解析不变。
- 格式化结果重新解析后归属不变，且幂等。

## 4. 非目标

- 不改变 entry 分隔规则，不放宽 value context 对 `else` 的要求。

### 表面语法增量

- **受影响入口与规则 ID**：Guide 06 的 `if` 表达式与 `when` entry；实现入口 `parse_if`。
- **纯 CFG 与冲突变化**：GNU Bison 2.3 最小文法（`if`、`when` entry、分隔符）改动前后同为 2 个 shift/reduce，
  都来自既有的悬垂 `else` 与“分隔符后仍可接 `else`”，没有新增冲突。新规则按两个 token 前瞻表达为 `ELSE_ARROW`。
- **软关键字、词法与换行影响**：不新增关键字；`else` 与 `->` 之间的换行、CRLF、空行和注释沿用既有的有效 token 前瞻。
- **恢复边界与资源合同影响（R1–R5）**：只在 `when` 分支体内生效，前瞻固定为一个有效 token，不改变线性扫描与递归预算；
  `when` 之外仍由 `if` 取走 `else` 并在 `->` 处报 L0056。
- **正反例与边界见证矩阵**：见 `parser_when_else`，含换行、`;`、注释、嵌套 `if` 与 `when`、错误恢复；参考解析器同步对照。
- **下游同步范围**：Formatter 往返与独立参考解析器已同步；Tree-sitter 文法未改，其在此形状上的归属未单独核对。

## 5. 验收标准

- [x] 正例：换行、`;`、注释间隔、嵌套 `if`、嵌套 `when`，两入口行为一致
- [x] 反例：`when` 外的 `else ->` 仍报语法错误，value context 的 `if` 缺 `else` 仍报 L0057
- [x] 格式化幂等；LSP 改写不改变归属
- [x] 表面语法增量门禁：规则归属、恢复边界与正反例已核对

## 6. 实施计划

1. [x] 先写失败测试 → 验证：旧实现失败
2. [x] 修改 `if` 的 `else` 前瞻 → 验证：Parser、格式化与 LSP 定向测试

## 7. 验证记录

| 验收项 / 命令 | 结果 | 未运行原因 |
|---|---|---|
| 修前证据 | 新测试在旧实现上失败：前端 `parser_when_else` 6 项与参考解析器对照 1 项、原生 1 项、LSP 2 项 | — |
| 前端：`parser_when_else`、`parser_f3d_reference_diff`、`formatting` 等 Parser 目标 | 通过，0 失败 | 其余目标由 PR 的 CI 覆盖 |
| LSP：`cargo test -p lang-lsp`（四 Spec 合流后） | 439 通过，0 失败 | — |
| 原生：`nullable_when_copyable`，两入口 | 通过 | Linux 未在本地运行 |
| 三个受影响 crate 的 clippy 与 fmt | 通过 | — |
| 独立复核 | 主代理逐行复核实现；`when` 转 `if` 时无 `else` 的结果会取走外层 `else`，已不再提供该改写 | — |

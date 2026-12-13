# SPEC-0944：可实测的已知限制页

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护 `docs/tutorials/known-limitations.md` 或其检查脚本时 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 无语言语义变化；记录 Phase 4/5 原生后端的当前缺口 |
| 语言规范 | 不改变 Guide |
| 路线图 | V6（使用材料与已知限制） |

## 背景

V6 要求发行材料写明已知限制。此前没有这样的页面；这几轮实测发现若干“符合 Guide、`kovenc check` 通过、
但原生构建失败”的写法，用户只能在构建时看到 `UnsupportedNode` 这类内部名称。

## 设计

- `docs/tutorials/known-limitations.md`：每条限制一段 `limit-<id>` 源码与一段可运行的 `fix-<id>` 绕行写法。
- `docs/tutorials/known-limitations.json`：每条的精确构建 stderr 与绕行写法的 stdout。
- `scripts/check_known_limitations.py`：逐条执行。`limit` 必须 `check` 退出 0 且 `build` 以退出码 2 精确失败、
  不留产物；`fix` 必须 `run` 退出 0 并输出约定文本。限制被修好时检查失败，迫使删改该条，页面不会过期。
- CI：在词频检查之后增加 `Known limitations still reproduce (SPEC-0944)` 步骤，并登记路径过滤。

## 首批条目（main 5034c770e 实测）

| id | 现象 | 绕行 |
|---|---|---|
| `nullable-scalar-field` | 类带 `Long?` 等可空标量字段 → UnsupportedNode | 非空字段加存在标记 |
| `try-on-library-call` | 直接对标准库调用用 `?` → UnsupportedNode | 普通函数中转后再 `?` |
| `elvis-call-argument` | `?:` 直接作实参 → UnsupportedNode | 先绑定局部 `val` |
| `nullable-string-payload-test` | `is Ok` 分支内直接 `r.success == null`（`String?` 载荷）→ InvalidModel／MissingFact | 先绑定局部 `val` 再判空 |

实测时已修好、未列入的候选：`when` 分支内 `if` 表达式、从 `Result` 移出 MoveOnly 载荷（SPEC-0935 后可运行）。
`nullable-string-payload-test` 是内部模型错误而非“暂不支持”，属于缺陷，修复归 refine（E3）。

## 非目标

- 不修复任何条目（均属 refine/E3 范围）。
- 不把本页作为规范：条目只描述当前实现事实。

## 验收

| 项 | 证据 | 结果 |
|---|---|---|
| 清单与代码块一一对应；修好的限制使检查失败；绕行输出不符使检查失败 | `scripts/tests/test_known_limitations.py`（假 CLI） | 实现前导入失败（红），实现后 3 项通过 |
| 首批 4 条在真实 kovenc 上复现，绕行写法输出一致 | `python3 scripts/check_known_limitations.py` | 4 条通过 |
| CI 接入未破坏既有 workflow 合同 | 引用 `ci.yml` 的 13 个脚本测试模块共 220 项 | 通过；`test_ci_toolchain_image` 1 项失败为既有本机问题（macOS 无 sha256 校验输出），与本片无关 |
| 文档结构 | `check_docs.py` | 通过 |

# SPEC-1324：MoveOnly 判等操作数的借用与提前退出

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对值类、枚举或类型参数 `==` 的右侧含 `return`、`break`、`?` 或移动左侧时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@affb84443` |
| 所属 Phase | 3、4 |
| 路线图 | [L1](../../roadmap/by-stage.md) |
| 规范 | [Guide 10](../../guide/10-ownership-borrowing-drop.md)（保持 `v0.99`，不升级版本） |

## 目标与边界

MoveOnly 值类、枚举与类型参数（含可空形式）的 `==`、`!=` 只借用两侧。前端原先只为 `String` 判等登记这一规划，其余类型的左侧因此在右侧提前离开时漏析构，后端报内部错误；右侧移走左侧时也没有诊断。

- 所有权检查与析构规划统一走既有的二元借用路径：左侧活到右侧求值结束，提前离开时由该出口析构一次。
- 右侧移走左侧报 `L0135`。
- 右侧不返回（如 `error(...)`）时整个判等不再继续。

### 显式边界（未纳入本片）

- 类字段作操作数（`h.v == VS("ab")`）与 MoveOnly 的 `T? == T` 混合判等仍为 `UnsupportedNode`。

## 验收

`native_cli narrowing_after_exit` 的 `move_only_equality_*` 两个用例，含临时值、局部、带括号的操作数、`return`、`break`、`?` 与诊断边界。

## 本地实测

macOS arm64，LLVM 21.1.8。

- 合流候选 `6a52ec4a8`：fmt、workspace clippy、`lang-frontend`、`lang-codegen`（4369 条）、`lang-lsp` 全量通过；conformance 探针 199/199、程序 13/13，无回归；已知限制页通过。
- 随机门禁种子 40–47 共 1920 例：1883 通过，37 明确未实现，0 缺陷。
- 其后把四个超过 1000 行的文件按职责拆开（纯搬移），`native_cli` 定向 369 条通过，含本片用例。
- `native_cli` 全量、Linux 与 ASan/LSan 未在本机跑完，由合并候选 CI 覆盖。

# SPEC-1323：发散 Elvis 之后与闭包捕获中的判空证明

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `x ?: return` 之后再读 `x`，或回调读取外层已判空的捕获时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@affb84443` |
| 所属 Phase | 4 |
| 路线图 | [N03、N04](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md)（保持 `v0.99`，不升级版本） |

## 目标与边界

- `val v = x ?: return ...`（以及 `continue`、`break`）之后继续读取 Copyable 可空变量 `x`，沿用非空边取出的载荷；重新赋值后证明失效。
- 同步回调读取外层已判空的 Copyable 可空捕获。闭包体没有自己的判空边，因此逐次从捕获槽受检取出，空边以 abort 收尾，不写成未定义行为。
- Elvis 左侧直接调用的标量实参可以是带符号字面量，如 `f(-7) ?: 0`。

### 显式边界（未纳入本片）

- 闭包内对捕获使用 Elvis（`it + (n ?: 5)`），以及已判空的 `String?` 等 MoveOnly 捕获，仍为 `UnsupportedNode`。

## 验收

`native_cli narrowing_after_exit` 的前三个用例，均经单文件与项目两个入口。随机门禁（SPEC-1350）随之重新放开该形态，生成器版本升为 `generated-lowering-v2`。

## 本地实测

macOS arm64，LLVM 21.1.8。

- 合流候选 `6a52ec4a8`：fmt、workspace clippy、`lang-frontend`、`lang-codegen`（4369 条）、`lang-lsp` 全量通过；conformance 探针 199/199、程序 13/13，无回归；已知限制页通过。
- 随机门禁种子 40–47 共 1920 例：1883 通过，37 明确未实现，0 缺陷。
- 其后把四个超过 1000 行的文件按职责拆开（纯搬移），`native_cli` 定向 369 条通过，含本片用例。
- `native_cli` 全量、Linux 与 ASan/LSan 未在本机跑完，由合并候选 CI 覆盖。

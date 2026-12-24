# SPEC-1320：名义值的 `T? == T` 混合判等

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对值类或枚举的可空与非空混合比较时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@769de5c30` |
| 所属 Phase | 4 |
| 路线图 | [L1](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md)（保持 `v0.99`，不升级版本） |

## 目标与边界

Guide 03 允许 `==` / `!=` 比较 `T` 与 `T?`。本片让值类与枚举的混合比较先把非空侧适配为 `T?`，再沿用既有同型可空比较。两个操作数各求值一次，空值与任何现存值不相等。

### 显式边界（未纳入本片）

- 普通类、未满足 `Equatable` 的类型仍按 `L0085` 拒绝。

## 验收

- `mixed_nullable_nominal_equality`：双入口用例，含两种操作数顺序、求值顺序、空值与枚举。

## 本地实测

macOS arm64，LLVM 21.1.8。

| 验收项 | 目标与过滤器 | 实测结果 |
|---|---|---|
| 双入口回归 | `native_cli mixed_nullable_nominal_equality` | 1 passed |

合流批次的全量结果见 [SPEC-1322](1322-v1-n03-nullable-inline-boundaries.md)。

## 未运行项

- Linux、ASan/LSan 与 `leaks` 由合并候选 CI 或后续复核覆盖，本机未运行。

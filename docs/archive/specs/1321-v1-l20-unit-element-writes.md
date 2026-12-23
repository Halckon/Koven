# SPEC-1321：`Unit` 元素的追加、插入与替换

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `MutableList<Unit>` 与 `Array<Unit>` 的写入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@769de5c30` |
| 所属 Phase | 4 |
| 路线图 | [L20](../../roadmap/by-stage.md) |
| 规范 | [Guide 12](../../guide/12-collections-destructuring.md)（保持 `v0.99`，不升级版本） |

## 目标与边界

Guide 12 规定 `Unit` 可作容器元素。本片放开 `MutableList<Unit>` 的 `add`、`insertAt` 与下标替换，以及 `Array<Unit>` 的下标替换；构造端原已支持。

### 显式边界（未纳入本片）

- `List<Unit>.getOrNull(i) ?: call()` 仍为 `UnsupportedNode`。

## 验收

- `unit_element_writes`：双入口用例，核对下标与右侧的求值顺序和写入后的长度。

## 本地实测

macOS arm64，LLVM 21.1.8。

@@RESULT@@

## 未运行项

- Linux、ASan/LSan 与 `leaks` 由合并候选 CI 或后续复核覆盖，本机未运行。

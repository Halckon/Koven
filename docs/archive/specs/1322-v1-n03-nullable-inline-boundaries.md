# SPEC-1322：可空内联载荷的借用收窄与合流边界修复

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对借用形参 `List<T>?`、值类 `?` 判空后的读取，或可空安全成员的运行时依赖时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@769de5c30` |
| 所属 Phase | 4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md)（保持 `v0.99`，不升级版本） |

## 目标与边界

SPEC-1295–1321 合流后的独立复审找到几类「前端放行、后端报内部错误」的组合。本片逐一接通，或改为明确的 `UnsupportedNode`：

- 借用形参 `List<T>?`、`MutableList<T>?`、`Array<T>?` 与 MoveOnly 值类 `?` 判空后，借出载荷的共享视图供 `.size` 与 Borrow 实参使用，调用方仍持有原值。
- `Map<K, V>?` 与 `MutableMap<K, V>?` 调用临时值可以配发散右侧（`?: return ...`）。
- `List<String?>` 元素的 `?.clone()` 在判空与复制期间借出元素，两条边各自归还。
- `?.size`、`?.isEmpty()` 自行登记所需的 `Int`、`Boolean` 与 `abort`，不依赖程序其他部分。
- 字段容器的 `Unit` 元素替换，以及 `inout` 形参的可空或枚举 MoveOnly 判等，报 `UnsupportedNode`。
- `MutableList` 清空或删到零长度后，析构按容量判断是否释放缓冲区。原先按长度判断，会泄漏缓冲区；该问题早于本批。

### 显式边界（未纳入本片）

- 判空后的下标读取（`q[i]`）、枚举载荷的 Borrow 实参与 `Map?` 借用形参的 `.size` 仍为 `UnsupportedNode`。
- 判空后读取借用值类的 `String` 字段（`q.s`）仍以内部错误结束，早于本批，待后续切片。

## 验收

- `nullable_storage_boundaries`：6 个用例，含双入口运行、下标求值次数、析构次数与两类拒绝边界。
- `mutable_list_drop_releases_by_capacity_instead_of_length`：核对析构 IR 的释放条件。

## 本地实测

macOS arm64，LLVM 21.1.8。

- 合流候选 `6a52ec4a8`：fmt、workspace clippy、`lang-frontend`、`lang-codegen`（4369 条）、`lang-lsp` 全量通过；conformance 探针 199/199、程序 13/13，无回归；已知限制页通过。
- 随机门禁种子 40–47 共 1920 例：1883 通过，37 明确未实现，0 缺陷。
- 其后把四个超过 1000 行的文件按职责拆开（纯搬移），`native_cli` 定向 369 条通过，含本片用例。
- `native_cli` 全量、Linux 与 ASan/LSan 未在本机跑完，由合并候选 CI 覆盖。

## 未运行项

- Linux 与 ASan/LSan 由合并候选 CI 覆盖，本机未运行。

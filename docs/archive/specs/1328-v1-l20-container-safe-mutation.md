# SPEC-1328：顺序容器变异成员的不 abort 版本

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `removeAtOrNull`、`tryInsertAt`、`swapOrNull` 或 Elvis 左侧 `inout` 调用时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-batch24-integration@3bba23250` |
| 所属 Phase | 2、4 |
| 路线图 | [L20](../../roadmap/by-stage.md)、[N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md) 的不 abort 版本规则；[Guide 12](../../guide/12-collections-destructuring.md)、[Guide 05](../../guide/05-declarations-callables.md#内建只读成员) 就地修订（用户 2026-12-24 裁定补安全版本，不设例外） |

## 目标与边界

Guide 09 要求会 abort 的标准 API 提供返回 `T?` 或 `Result` 的版本。`removeAt`、`removeFirst`、`removeLast`、`insertAt` 与 `swap` 此前没有。

- `koven.builtin` 新增 `MutableList.removeAtOrNull`、`removeFirstOrNull`、`removeLastOrNull`、`tryInsertAt`，以及 `Array`、`MutableList` 的 `swapOrNull`，无需 import。失败时容器不变。
- `tryInsertAt` 返回 `Result<Unit, T>` 而不是 `Boolean`：越界时必须把 `own` 元素还给调用方，否则 `MoveOnly` 元素会被静默析构。忽略结果报 L0171。
- 泛型函数构造的枚举在代入后整体可复制时（`Result<Unit, T>` 代入 `Int`）现在可以编译；此前只有 `MoveOnly` 代入可用。
- Elvis 左侧接受独占借用具名位置的直接调用：`xs.removeFirstOrNull() ?: -1`、`take(&xs) ?: 0`、`counter.next() ?: 0`。独占借用在调用返回时结束，不移走所有者，两条分支的清理相同。此前任何 `inout` 调用都不能直接接 Elvis。

### 显式边界（未纳入本片）

- 元素类型可空（`MutableList<Int?>`）时，三个 `remove…OrNull` 无法编译：泛型函数返回 `T?` 而 `T` 本身可空时，降级尚不支持，普通用户泛型函数同样如此。
- 带 `deinit` 的元素不能写 `xs.removeLastOrNull() ?: Res(9)`；先绑定再判空，或右侧写 `return`/`break` 均可。这是 owned Elvis 汇合的既有限制（N03）。
- 标量 Elvis 链的惰性位置不接受这些调用（`a ?: xs.removeFirstOrNull() ?: 0`）；`String`、普通类等 owned 链可以。
- 与 `insertAt` 不同，`tryInsertAt` 的元素实参不按 receiver 的 `T` 定型，这是可信扩展的既有推断规则。`MutableList<Long>` 须写 `5L`，`null` 与空的 `listOf()` 须先绑定到带类型标注的局部变量。
- 接 Elvis 时，receiver 须是局部变量、其直接字段或 `inout` 形参；`this.next() ?: 0`，以及以 `xs.size - 1` 作实参再接 Elvis，仍无法编译，先绑定结果即可。
- `inout` 形参或 `this` 的字段（`q.items.removeFirstOrNull()`）仍不能作 `inout` 扩展的 receiver。

## 验收

`native_cli container_safe_mutation`：命中、越界、负下标与空列表；元素的交付、交还与析构次数；数组、字段与泛型 `inout` 形参作 receiver；可复制与 `MoveOnly` 元素的插入；左侧与惰性位置的 Elvis；L0171 与 L0134 负例。

## 本地实测

macOS arm64，LLVM 21.1.8，SPEC-1327–1329 合流候选。

| 验收项 | 实测结果 |
|---|---|
| `native_cli` 定向：`container_safe_mutation`、`elvis`、`collection_`、`enum_`、`result_`、`builtin_members` | 379 条通过 |
| `lang-codegen` 的 `refine` 单元测试 | 625 条通过，60 条原本标为忽略、未运行 |
| `lang-cli` 单元测试（含标准源身份） | 107 条通过 |
| 离线所有权内核 CI 任务的全部步骤 | 通过 |
| `lang-codegen`、`lang-cli` 的 clippy，fmt，尺寸门禁 | 通过 |

`native_cli` 全量、`lang-frontend` 全量、Linux 与 ASan/LSan 未在本机运行，由合并候选 CI 覆盖。

# SPEC-1329：`Array` 与 `MutableList` 的原地排序

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `sort`、`sortWith` 的合同或 `inout` 字段 receiver 降级时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-batch24-integration@3bba23250`，合入 `feat/s3-inplace-sort@9323bcd30` |
| 所属 Phase | 2、4 |
| 路线图 | [S3](../../roadmap/by-stage.md) |
| 规范 | [Guide 12](../../guide/12-collections-destructuring.md) 就地修订：`sort` 系列移出非目标 |

## 目标与边界

- `koven.algorithms` 新增 `Array`、`MutableList` 的 `sort()`（`T : Comparable`，升序）与 `sortWith(comparator)`，须显式 import。
- 实现为基于 `swap` 的堆排序：最坏 O(n log n)、O(1) 额外空间，不复制也不析构元素，支持 `MoveOnly`；**不保证稳定性**，相等元素的相对次序未定义。
- 为此接通两处降级：局部变量的直接可变字段作 `inout` 扩展的 receiver（`bucket.items.sort()`），以及 `inout` 形参容器的元素作借用实参。

### 显式边界（未纳入本片）

- `sorted()`、`reversed()`、`retainAll`、`removeAll` 与稳定排序仍不提供。
- `inout` 形参或 `this` 的字段作 receiver（`this.items.sort()`）仍无法编译。
- 比较器返回不一致的次序时，结果的排列未定义，但不会丢失或重复元素。

## 验收

`native_cli collection_sort`：标量、`Char`、`String`、`Double` 与空、单元素容器；`MoveOnly` 元素不复制、不多析构；泛型 `inout` 形参与可变字段；L0161、L0165、L0134、L0135 负例。

## 本地实测

macOS arm64，LLVM 21.1.8，SPEC-1327–1329 合流候选。

| 验收项 | 实测结果 |
|---|---|
| `native_cli` 定向：`collection_`、`inout_`、`builtin_members`、`element_` | 158 条通过 |
| `lang-codegen` 的 `refine` 单元测试 | 625 条通过，60 条原本标为忽略、未运行 |
| `lang-cli` 单元测试（含标准源身份） | 107 条通过 |
| 离线所有权内核 CI 任务的全部步骤 | 通过 |
| `lang-codegen`、`lang-cli` 的 clippy，fmt，尺寸门禁 | 通过 |

`native_cli` 全量、`lang-frontend` 全量、Linux 与 ASan/LSan 未在本机运行，由合并候选 CI 覆盖。

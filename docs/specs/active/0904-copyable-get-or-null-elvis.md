# SPEC-0904：顺序容器 Copyable 标量的 Elvis 回退

> **性质**：实施合同及验收账本 · **状态**：in-progress · **读取时机**：核对顺序容器可空索引回退 · **唯一真源**：本切片的交付范围和验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4 |
| 基点 | 联合树 `ee57c638e213601194c3a175dc07d013aba92789`（未提交的本地候选树，无法直接检出；本账本随交付提交 [`489d7119ce`](https://github.com/Halckon/Koven/commit/489d7119ce9ddd0a0494d309e51f6e86ddfd92b2) 入库） |
| 路线图 | [L20](../../roadmap/by-stage.md#p3-语言增量) |
| 前置 Spec | [SPEC-0873](0873-copyable-container-get-or-null.md)、[SPEC-0891](0891-copyable-parameter-elvis.md)、[SPEC-0760](0760-copyable-map-lookup-elvis.md) |
| 语言规范 | [Guide 12](../../guide/12-collections-destructuring.md#索引是-place不是隐式-owned-返回) |

## 交付范围

编译器已识别的顺序容器 `getOrNull` 标量结果可以直接交给 Elvis。左侧为可空、可复制标量，
正常完成时右侧支持同型字面量、名称和返回同型值的零实参函数调用。先求值接收者，再求值下标。
可空元素中的空值与越界均走回退分支。命中分支只读取存在的载荷。下标提前返回时结束原查找
和借用路径，回退表达式在这条边不可达。参数和 Map 查询继续使用各自已有的类型和完成条件。
通用类型规划仍会预扫不可达的布局表示。若回退构造当前不支持的 `MutableMap<Int, String?>`，
两入口仍在 native lowering 报 `UnsupportedNode`。该边界按阶段规划继续跟踪。

## 验收

- 历史同源样本的单文件和项目入口均通过检查。候选前原生首错为 Phase 4
  `UnsupportedNode`，回执 SHA-256 为
  `a171cf9bb33c2521eaa8896b41c482770e1987da924d3c050e317e7bce375de3`。
- 历史 macOS arm64 候选双入口通过原生检查，覆盖正常命中、负数与上界下标、空值、
  零值、Boolean false、Char 与回退的可见求值顺序。回执 SHA-256 为
  `107a88cbbbda9e1c94984183701970d9069d5dea0dd1fdd7f873a554bfeb76ef`。
  两入口下标提前返回时均依次打印接收者和 42，回执 SHA-256 为
  `b18b0acd14ac07e61a7c1b3d8202aebd2a82261618be4c6c97d6acf7647d765c`。
- 固定 Linux x86_64 的两项原生回归在单文件和项目入口通过。同一次验收也通过原有的
  参数和 Map Elvis 三项回归。顺序容器和 Map 的 SSA／LLVM 定向检查均通过。
- 不可达 Map 布局对照在两入口通过 check 并于 native lowering 报 `UnsupportedNode`。
  正式双宿主 CI 待验。

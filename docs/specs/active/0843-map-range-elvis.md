# SPEC-0843：Map 整数 Range 查询接 Elvis

> **性质**：实施合同和验收账本 · **状态**：in-progress · **读取时机**：维护整数 Range 的 Map 查询回退 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4 |
| 前置 Spec | [SPEC-0760](0760-copyable-map-lookup-elvis.md)、[SPEC-0841](0841-aggregate-get-or-null-elvis.md) |
| 路线图 | [N03](../../roadmap/by-stage.md#p2-补齐现有-guide-能力) |
| 语言规范 | [Guide 03 Elvis](../../guide/03-types-generics.md)、[Guide 12 Map 查询](../../guide/12-collections-destructuring.md#map--mutablemap-键值容器所有权规范) |

Phase 4 接收已检查且正常完成的 Map 查询，其值类型为 Copyable `IntRange` 或 `LongRange`。
下标和 `get(key)` 复用同一 MapGet 事实，核对非空查询载荷与可空结果布局。
命中边从该结果提取整个区间，仅缺项边执行既有形态的同型回退。接收者与键的求值、借用
和清理沿现有查询路径。交付限于这两种区间值和已支持的回退形态。

## 本地验收

- macOS arm64 与固定 Linux x86_64 各通过 7 项 `native_cli nullable_elvis` 回归。新增用例走
  同一源码的单文件和项目入口，交叉覆盖两种 Map 查询、区间两端、键的单次求值及仅缺项回退。
- macOS arm64 与固定 Linux x86_64 的定向 SSA 验收各通过一项。标量和 `IntRange` 各由同一个 `MapGet` 结果驱动分支，
  命中边从该结果取值，回退调用只在缺项边，生成 LLVM 验证通过。
- 文档结构及差异空白检查通过。候选语料登记仍为 159/164 探针、3/10 完整程序。
  正式 CI 与 sanitizer 待验。

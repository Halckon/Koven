# SPEC-0841：顺序容器 Copyable 聚合的 Elvis 回退

> **性质**：实施合同和验收账本 · **状态**：in-progress · **读取时机**：维护复合元素的可空索引回退 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4 |
| 前置 Spec | [SPEC-0668](0668-copyable-get-or-null-elvis.md)、[SPEC-0874](0874-copyable-get-or-null-unit-enum.md) |
| 路线图 | [L20](../../roadmap/by-stage.md#p3-语言增量) |
| 语言规范 | [Guide 12](../../guide/12-collections-destructuring.md#索引是-place不是隐式-owned-返回) |

Phase 4 核对已定型的顺序容器 `getOrNull` 标识和同型的 Copyable 可空结果。
现有布局支持的值类、枚举和整数 Range 复用标量路径的 `NullableTake` 和合流。
先执行既有接收者和下标路径，存在时复制活动值，缺失时才执行既有形态的回退。
元素本身为可空时沿容器既有折叠规则，空元素与越界走同一回退。
下标提前返回后不再建立回退边。

验收覆盖三类聚合在单文件与项目入口的历史红证、空值与越界、枚举的零标签、
值类字段和 Range 内容。定向回归保留标量与 Map 的现有准入及提前返回。

## 本地双宿主回执

macOS arm64 和固定 Linux x86_64 各通过 11 项定向原生测试。
三份同源样例在父候选的 macOS 两入口通过检查并在原生报 UnsupportedNode。
此候选的两宿主、两入口按样例分别精确匹配原预期。扩展回归另外核对
可空值类元素折叠、下标提前返回时接收者只求值一次，以及此时跳过回退。
正式候选 CI 与 sanitizer 待验。

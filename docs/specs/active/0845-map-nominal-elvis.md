# SPEC-0845：Map 的 Copyable 值类和枚举查询接 Elvis

> **性质**：实施合同和验收账本 · **状态**：in-progress · **读取时机**：维护 Map Copyable 聚合查询的按需回退 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4 |
| 前置 Spec | [SPEC-0843](0843-map-range-elvis.md)、[SPEC-0841](0841-aggregate-get-or-null-elvis.md) |
| 路线图 | [N03](../../roadmap/by-stage.md#p2-补齐现有-guide-能力) |
| 语言规范 | [Guide 03 Elvis](../../guide/03-types-generics.md)、[Guide 12 Map 查询](../../guide/12-collections-destructuring.md#map--mutablemap-键值容器所有权规范) |

Phase 4 复用已验证的 Map 查询事实、可空 presence 及其 Copyable 载荷布局。
下标和 `get(key)` 查询已支持的值类或枚举后，存在边提取原值，缺项边才求值同型回退。
接收者、键、回退和词法清理沿现有路径，顺序容器沿用其原准入。合流仍要求查询可正常完成。

## 验收

在父候选的 macOS 编译器上，同一聚合查询源码的单文件和项目入口均通过 `check`，
原生报 `UnsupportedNode`。命中查询以既有 `!!` 取值的对照两入口都通过。
变更后 macOS arm64 和固定 Linux x86_64 各通过 10 项原生 Elvis 回归。新增双入口用例
核对零值字段、枚举首个空变体、指定 case 载荷、每键单次求值和仅缺项运行回退。
macOS 定向 SSA/LLVM 验证核对原查询、存在边取值和缺项边的唯一回退调用。

验收源树基于 `260881ea`。候选重放至 `481f24c4`，两版本的 Cargo/编译器、语料与 CI
文件逐字节一致，复用本地回执。候选语料登记为 159/164 探针、3/10 完整程序。

# SPEC-0758：具名可空标量的 Elvis 与插值

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：验收可空标量局部值经 Elvis 使用 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4 |
| 基点 | `3ade40a35266b790d56b90112f50001049a35e5d` 的 v1 合流候选 |
| 路线图 | [N03](../../roadmap/by-stage.md#p2-补齐现有-guide-能力)、[L3b](../../roadmap/by-stage.md#p3-语言增量) |
| 前置 Spec | [SPEC-0817](0817-integer-convert-or-null.md)、[SPEC-0891](0891-copyable-parameter-elvis.md) |

## 当前恢复范围

本次在 0843 候选之后恢复普通局部 `val Int?` 与同型、可继续执行的带符号整数字面量回退。
Phase 4 在普通局部初始化成功后登记解析出的符号，生成时还需确认当前槽存在。
存在边从现有 Copyable 内联包装取值，空边才计算常量右侧，沿同一合流再次使用。
这涵盖 `toIntOrNull()` 局部绑定在插值中的 `converted ?: -1` 写法。

## 历史候选验收

- 冻结 macOS 基点在原 `query_pipeline` 的整数尾部和另一份定向回归的两入口均通过 check，
  run 报 Phase 4 `UnsupportedNode`。红回执 SHA-256 为
  `484b23072c95d40bb1d1bf2b55698b46b6029e19a0f5bb74b8ad03d511935143`。
- macOS 双入口的原生测试
  `local_nullable_conversion_elvis_interpolates_and_calls_fallback_only_when_absent` 转绿。
  存在的零、42 和越界三条路径保留精确输出，只有空值才执行有副作用的 fallback。
  原整数尾部输出 `toIntOrNull: 42, -1`。八项公开命令的 macOS 绿回执 SHA-256 为
  `a8931bd3c0491c0d7c4de0481d5c377a5667454d9c4264f5e5f9e27e403ac724`。
- 独立复审另核对整数最小值、显式正号、嵌套 nullable 表达式、Map 缺项、循环内定向析构及 Inout
  读取后写回。原始 `query_pipeline` 的 `::isHigh` 首败保留在 N04。

## 当前合流验收

- macOS arm64 和固定 Linux x86_64 的 9 项原生 Elvis 回归均通过。macOS 初次并行有 4 项触及
  每次运行的 10 秒上限，使用同一二进制逐项重试后这 4 项均通过。新增用例覆盖零、42、溢出，
  并从原程序提取整数转换尾段。两入口都输出 `toIntOrNull: 42, -1`。
- 原始整程序仍先到第 54 行的 Double 插值阻塞。候选继续登记 159/164 探针、3/10 完整程序。
- 正式 CI 与本切片的 sanitizer 尚待验证。

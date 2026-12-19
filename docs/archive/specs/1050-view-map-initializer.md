# SPEC-1050：同步列表初始化器中的 View.map

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 View.map、共享视图借用和同步列表初始化器时 · **唯一真源**：本片范围与证据

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `main@c073a06954da56174d26c2ce40f44c3f9e2bc463` |
| 所属 Phase | 3、4、5 |
| 路线图 | [S3](../../roadmap/by-stage.md) |
| 规范 | [Guide 12](../../guide/12-collections-destructuring.md)、[Guide 07](../../guide/07-calls-lambdas-closures.md) |
| 既有表面 | [SPEC-0980](0980-collection-algorithms-batch-a.md) |

## 目标

兑现已启用的 `View<T>.map`。从实际视图起点依次借用元素，每个元素只调用一次回调。
空视图不调用回调。保留源容器与视图的借用关系，返回列表持有回调的结果。

在已有范围下标授权的标准源中实现取值。同步初始化器只借用描述符，必须有可验证的
捕获与使用关系。继续拒绝把视图作为普通值存储、转交或逃逸。不增加公共 API 与 ABI，
不推广到任意闭包，不修改通用下标权限。

## 实现边界

- [ranges.ko](../../../crates/lang-std/koven/algorithms/ranges.ko) 在已有授权范围内按相对下标借用
  `this[index]`。前端将元素借用关联到真实 receiver，SSA 复用 `RangeElementPlace`。
- 仅可信扩展的 Borrow receiver 可以共享捕获进直接传给 `List` 的同步初始化器。
  [类型验证器](../../../crates/lang-codegen/src/ssa/verify_types/range_initializer.rs) 独立核对
  闭包的构造、借用、生成和释放，以及环境字段到视图元素的使用关系。

## 验收

复现输入取自[基点的已知限制页](https://github.com/Halckon/Koven/blob/c073a06954da56174d26c2ce40f44c3f9e2bc463/docs/tutorials/known-limitations.md)
的 `limit-collection-map` 代码块，含末尾换行的 SHA-256 为
`4cf15cb54a930ba307ce4c51141c0761b528f7623b30d2dc6e3abf79a04fd00d`。
在 macOS arm64 使用同一份 `src/main.ko`，定向测试使用 `cargo test --locked --offline -j 3`。

| 验收项 | 测试目标与过滤器 | 实际结果 |
|---|---|---|
| 原始 `xs.drop(1).map` | `kovenc check`、`run src/main.ko`、`run --project project.toml --entry main` | 修复前检查成功，单文件运行报 `UnsupportedNode` 并退出 2。修复后两入口均退出 0，标准输出逐字等于 `6\n` |
| 元素借用、重载与下标权限 | `lang-frontend` 的 `ownership_range_receiver` 新例、`type_collection_algorithms`、`type_sequential_membership`、`type_trusted_extension` 的顺序容器与视图借用例 | 12 项通过。内存和项目输入均将共享元素借用关联到捕获的 receiver，无新增借用绑定 |
| 真实标准源与权限隔离 | `lang-std` 资产检查、`kovenc` 的 `standard_sources` 范围来源、伪造路径与扩展、名称冲突 | 5 项通过，原有 8 项借用返回来源不变 |
| SSA 与防逃逸 | `lang-codegen` 的 `view_initializer`、范围根与临时借用反例、范围源计数、来源查找、`fold`、carrier 与 `drop` 回归 | 11 项通过。闭包转发、视图转发、返回逃逸、环境复用、引用复用和 owned 捕获均在 LLVM 前被拒绝 |
| 双入口原生行为与负例 | `native_cli` 的 `collection_algorithms::`、`collection_first_last::` | 13 项通过。覆盖嵌套非零起点、空视图、顺序与次数、只读捕获、用户下标和捕获限制、首尾越界 |
| 回调返回新资源 | 扩展并单独复跑 `view_map_borrows_a_captured_offset_and_keeps_resource_drop_order` | 两入口均先析构结果元素 13、12，再析构源元素 3、2、1，各一次 |

回调修改外部计数器的 `View.map` 和 `List.map` 另作同形对照，均检查成功，原生运行仍报
`UnsupportedNode` 并退出 2。此次只覆盖无需修改外部状态的回调。
`Unit` 作为输入元素时，四类 receiver 的同形程序也均检查成功、原生运行退出 2。
以 Int 为输入且返回 Unit 的 List 和 View 对照可运行。可信来源与未导入对照补强后，
`type_collection_algorithms` 再次通过 5 项。范围引用例外没有新增 F6 证明。
本地未运行全量测试、Linux 验收或发布门禁。

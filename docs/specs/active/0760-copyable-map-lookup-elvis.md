# SPEC-0760：Map 标量查询直接接 Elvis

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：维护 Copyable Map 查询结果或验收 `query_pipeline` 的结构键片段 · **唯一真源**：本片实现和验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4 |
| 基点 | `65e750b5dc4f04b8ed70c212318f5ec7ded3dad4` 的 v1 合流候选 |
| 路线图 | [N03](../../roadmap/by-stage.md#p2-补齐现有-guide-能力) |
| 前置 Spec | [SPEC-0865](0865-structural-map-keys.md)、[SPEC-0891](0891-copyable-parameter-elvis.md) |
| 语言规范 | [Guide 03 基础表达式](../../guide/03-types-generics.md)、[Guide 12 Map 查询](../../guide/12-collections-destructuring.md#map--mutablemap-键值容器所有权规范) |

## 交付

Refine 将正常完成的 Map Copyable 标量查询直接交给现有同型 Elvis 分支。核对同一 MapGet 描述符
的来源、标量载荷和可空结果类型。下标与 `get(key)` 共享已验证的 MapGet、借用与清理路径。
命中边读取完整载荷，只有缺项边求值原有受支持的 fallback。查询次数、键的借用和析构复用既有事实。
本片覆盖完成求值的非 nullable 标量值查询及现有可继续的 fallback。

## 历史验收

- 冻结 0758 macOS CLI 的两入口都通过原 `Bucket<Int>`、`bucketLabel`、`borrow val tag` 和报告的
  独立片段；泛型接口总分也以 Double 数值比较通过。把 `bucketLabel(bucket)` 直接放进拼接仍报告
  L0164。原 `query_pipeline` 的 `::isHigh` 首败早已由 SPEC-0755 固定，本片验证独立尾段。
- 原始 75–82 行的结构键查询片段含按名反序解构、构造查询键和原输出。该片段、Int 键对照和新增
  原生回归两入口 check 均成功，原生退出 2、1，分类 `UnsupportedNode`。相同结构键查询先绑定
  `Int?` 再用 Elvis，两入口均成功，说明构造、查询和具名 Elvis 都已有支持。红证回执 SHA-256
  `7943ddd05b6ccb9c8ca79737ad6fe2909e9e6d725a172b0f08ec196e6ba0450c`。
- macOS arm64 / LLVM 21.1.8 的 `copyable_map_lookup_elvis_keeps_present_values_and_evaluates_fallback_only_on_miss`
  通过，覆盖键的求值次数、结构键命中零值、缺项才执行 fallback，以及再次读取原 Map。冻结 CLI
  的四份同源输入在两入口共八次运行均成功，stdout 逐字节一致，stderr 为空。原尾段输出
  `map key (us, t1): 3`。绿证回执 SHA-256 `41bfe6323cca7ff3f7444fd1737eeedf9774e98f34d96147b02d5faa1e68dad9`。
- macOS 两入口另验证只读 Map 的 Boolean `false`、Float 的零、Double 的宽值和缺项。由函数返回的
  临时 Map 先于 key 求值，只有缺项调用 fallback。补充回执 SHA-256
  `ab2e8ddd8981ad39f04300a25b999c84e4b20a3ac24def4551c3deeaffa708f0`。
- `copyable_map_elvis_branches_on_the_original_query_and_calls_fallback_only_on_miss` 通过。SSA 从唯一
  `MapGet` 的结果判断存在性，命中边取原结果的载荷，缺项边才调用 fallback。Verifier 与 LLVM 渲染通过。
  同一候选的 `lang-codegen --lib` Clippy（`-D warnings`）通过。
## 当前候选验收

- 固定 Linux x86_64 的 `native_cli nullable_elvis` 三项通过。原始 Map 尾段与内建 Int 键对照各走单文件和项目入口，四次运行均退出 0，stdout 精确匹配。
- 冻结原稿（保留 `::isHigh`）已由 [SPEC-0837](0837-unbound-top-level-function-reference.md) 接通，现为 conformance
  通过程序：`conformance_gate.py` 的 `query_pipeline` 两入口 `pass_run`，`project_cli v1_refine_acceptance`
  直接运行原稿，不再替换为 `isHigh`。此前“两入口先报 `FE:L0165`”的记录已过时。
- 固定 Linux 的定向 SSA 回归通过，存在性分支使用唯一 MapGet，命中取该查询的载荷，缺项才调用 fallback。
- 正式双宿主 CI 待验。

# SPEC-0870：Map 可空标量的非终止访问

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：检查缺键和可空标量载荷 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | Phase 4 |
| 移植基点 | 候选树 `ee57c638e213601194c3a175dc07d013aba92789`（未提交的本地候选树，无法直接检出；本账本随交付提交 [`45168d116c`](https://github.com/Halckon/Koven/commit/45168d116c946173f0298fb7a85c1c28bec4a5f2) 入库），先应用 SPEC-0869 |
| 路线图 | [L20](../../roadmap/by-stage.md#p3-语言增量) |
| 前置 Spec | [SPEC-0869](0869-floating-container-storage.md) |
| 语言规范 | [Guide 12 Map / MutableMap](../../guide/12-collections-destructuring.md#map--mutablemap-键值容器所有权规范) |

## 范围

Map 槽位接入已有的可空整数、Boolean、Char、Float 和 Double 表示。同一编译单元已为
普通 Map 查询登记同型存在标记和载荷时，槽位复用该布局。条目占用与值的存在标记相互
独立。缺键时 `withValue` 返回 false。命中时同步借用真实槽位、调用一次并返回 true，
回调可以读到 null 或已存在的标量。 `requireValue` 借用确定存在的 nullable 槽位。
旧按值查询、可空值的 remove 和借用冲突沿已有边界。

## 历史证据

- 历史同源的 `Int?` 和 `Double?` 用例在两入口 check 均通过，原生阶段先报
  `UnsupportedNode`。基线回执 SHA-256 `26d39539820114c40f98608ba6c27bcf829cd23d2097312432f723e87c21df38`。
- 历史 macOS arm64 候选的两例各在单文件与项目入口通过，覆盖 checked 运算结果、缺键、
  null、覆盖、只读 Map、Double 负零与 NaN。回执 SHA-256
  `d864b64b7eea83b66931466380d64cb0f1f46e0f6a68b92734cc35c2e22ebcbc`。
  同一历史线通过六项共享布局回归及五项已有的 Map 共享读取回归。
- 历史邻接对照在两入口验证 Boolean false、Char、Float NaN 和 `requireValue` 命中 null/42。
  可空值的 get／下标首报 L0130，原生可空值 remove 保持 `UnsupportedNode`。回执 SHA-256
  `2ce22ae9e7365d4d3482716ef872f19ce242506b5a40eb97aefc374aa53cb46b`。

## 当前移植验收

- 固定 Linux x86_64 的两项 `nullable_map_with_value` 回归通过单文件与项目入口。
  checked 运算测试复用 [SPEC-0819](0819-checked-integer-arithmetic.md)。Double 槽位另验同一编译单元先登记普通 Double
  查询结果再复用布局，扩充源码的 SHA-256 为 `23666919e901cd81313a124fc56de9d9ef7956c0fcf031e643531b771af3243f`。
- 六项 `map_promotion_contract_tests` 通过。两入口的历史邻接源码实跑仍区分 Boolean false、Char、
  Float NaN，`requireValue` 对命中槽位读出 null 与 42，`get` 与下标继续报 L0130。
  正式双宿主 CI 和 Linux sanitizer 回执待验。
- 原始验收探针与程序沿用基点的期望和通过数。

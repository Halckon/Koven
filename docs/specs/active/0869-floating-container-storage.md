# SPEC-0869：浮点顺序容器与 Map 值的原生存储

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：检查浮点容器元素存储和 Map 查询结果等值 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | Phase 4 |
| 移植基点 | 候选树 `ee57c638e213601194c3a175dc07d013aba92789`（未提交的本地候选树，无法直接检出；本账本随交付提交 [`45168d116c`](https://github.com/Halckon/Koven/commit/45168d116c946173f0298fb7a85c1c28bec4a5f2) 入库） |
| 路线图 | [N05](../../roadmap/by-stage.md#p2-补齐现有-guide-能力) |
| 语言规范 | [Guide 12 顺序容器与 Map](../../guide/12-collections-destructuring.md)、[Guide 03 值语义能力](../../guide/03-types-generics.md#值语义能力) |

## 范围

Array、List 与 MutableList 的 Float、Double 及对应可空元素复用声明位宽和现有
存在标记。Map 接入非空 Float、Double 值，查找与删除继续交付原有存在标记和载荷。
两个浮点查询结果都存在时才读取载荷并执行 IEEE 等值比较。正负零相等，NaN 不等于
任何值。Map 键仍要求 Hashable。可空标量 Map 槽位的接入见 [SPEC-0870](0870-nullable-scalar-map-values.md)。

## 历史证据

- 历史基点 `acaf9d48ba07badcaa6dc8ace0720919286f28b2` 的单文件与项目 check 均通过。
  原生阶段的顺序容器报 `MissingFact`，浮点 Map 值报 `UnsupportedNode`。
  回执 SHA-256 `ab6d2502e23bf30b54e051e7a8cb5221aadd36f698c2073dbae0fe7e34242220`。
- 历史 macOS arm64 的两份源码均在单文件与项目入口通过，共四次原生执行，stderr 为空。
  顺序容器覆盖两种位宽、可空元素、扩容与移除。Map 例覆盖未命中、负零、NaN、浮点查询
  的等值及移除。回执 SHA-256 `26f0941c8b68e60172d9dbe119904a1e05dc55545ce47fb79ff76cbdb1913dd7`。
  同一历史线的两项 SSA／LLVM 定向回归通过。含 IntRange 键与非空 Double 值的独立
  组合例在两入口通过，回执 SHA-256 `330aeefb4e23a0fcb402bd6822603973720e6f967b61ef67fb313f8167bb96c8`。

## 当前移植验收

- 两份历史 Koven 源码逐字节复用。顺序容器源码 SHA-256
  `b87b4f399f43b7eb0070cdfa4933ac948f6ef9120b03bde0bc311393447a04e0`，
  Map 源码 SHA-256 `41a9b4d04266293671f6ee07004ecfd3e497502ee9089e1ecdc572de2d0960bb`。
- 固定 Linux x86_64 的两项 `native_float_containers` 回归通过单文件与项目入口。
  两项 SSA 定向检查通过，核对两种原生位宽的 verifier 准入以及可空 List 的 LLVM 表示。
  既有 IntRange 键与 Double 值的组合源码在当前 Linux 两入口也输出原期望。
  正式双宿主 CI 和 Linux sanitizer 回执待验。
- 原始验收探针与程序沿用基点的期望和通过数。

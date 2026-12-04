# SPEC-0600：结构化 value class 的 Map 键

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：核对结构化 Hashable 键时 · **唯一真源**：本切片的交付与验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | Phase 2、4、5 |
| 基点 | `fac039d0a2c704bb7c826bd9baa5fd0b50e54889` |
| 前置 Spec | [SPEC-0596](0596-integer-map-keys.md) |
| 路线图 | [L1](../../roadmap/by-stage.md#p3-语言增量) |
| 语言规范 | [值语义能力](../../guide/03-types-generics.md#值语义能力)、[Map 键和值](../../guide/12-collections-destructuring.md#map--mutablemap-键值容器所有权规范) |

## 交付范围

单文件和项目的正常编译管线接受由已支持整数、Boolean、Char、String 字段组成的非泛型 inline value class，字段可以递归嵌套同类 value class。签名、函数体和 Refine 复用同一 Hashable 判定，Refine 另核对具体键、值的存储与调用权限，SSA verifier 检查整个键布局。LLVM 为每个被查询或写入的具体 aggregate 至多生成一对模块内部哈希和相等函数，按声明顺序读取字段并复用标量或 UTF-8 字节操作。查询、覆盖、删除和 rehash 使用同一键算法，键的相等与哈希独立于布局填充。

纯标量字段的值类沿用 Copyable 交付。含 String 字段的值类沿用现有 owning slot 和析构，查询借用原键的字段。本片限前述字段，Range 键另见 [SPEC-0618](0618-integer-range-map-keys.md)。泛型值类、enum、Nullable、Box 和 Unit 键仍待后续切片。SSA verifier 验证可哈希的结构表示，源码的 value class 身份由上游密封产物限定。

## 历史验收

- 0596 同基点编译器对包含嵌套值类的源码在普通单文件和项目入口均报 L0161。L0161 指向签名、局部标注、构造中的键类型。
- 原始 `query_pipeline` 源码 SHA-256 为 `fc533fb269521c8c20ee05f9112875d26e3e8af210f15df401f1c3a612f79847`。沿现有 conformance 单文件／项目变换，两个入口均由 `FE:L0161` 前移至 `FE:L0165`。单文件在 70:52–60（函数引用实参）和 84、85 行（`toIntOrNull`）报告下一组阻塞。整程序保持 `known_unimplemented`。
- macOS arm64 / LLVM 21.1.8，`cargo test --locked --offline -p lang-cli --test native_cli structural_map_keys::` 两项通过。每项在单文件及项目入口实际构建和执行。覆盖高半字不同的嵌套标量键，以及不同分配中含非 ASCII 和 NUL 的 String 字段。两组都独立检查同桶不同键、扩容、覆写、删除与只读转换后的查询。
- `cargo test --locked --offline -p lang-frontend --test type_map structural_map_keys` 两项通过。MemoryDocument 和 Rooted 均验证签名、构造和 Hashable 上界，并分别断言 Float、Double 嵌套字段在键类型上报告 L0161。
- `cargo test --locked --offline -p lang-codegen --lib -- map_type_verifier_rejects_a_nested_float_field map_structural_key_ir_reuses_helpers_for_repeated_field_types native_map_structural_string_key_releases_each_allocation_once` 三项通过。SSA 明确拒绝嵌套 Float。重复字段的三层值类总计产生三个哈希函数和三个相等函数。可执行分配拦截逐指针验证一个 Map 缓冲区和四个 String 字段各释放一次。
- 使用同一编译器的两种运行入口，`requireValue` 和 `withValue` 都可用具名 shared Borrow `MetricKey(String, Int)` 命中并读取 String 值。0596 基线中，`key in map` 对 Int 键也会报告 L0165。包含性验收使用 `contains`。

## 当前候选验收

- 固定 Linux x86_64 通过 `type_map` 全部 25 项，以及两项普通原生结构键用例，覆盖嵌套、字节相等、借用查询、扩容、覆写与删除。
- 同一份原始 `query_pipeline` 在单文件和项目运行入口均推进到 `::isHigh` 的 `FE:L0165`。原始 Map 尾段按 SPEC-0760 独立运行，两入口输出 `map key (us, t1): 3`。
- 固定 Linux 的两个定向 SSA／LLVM 回归通过，拒绝嵌套 Float 键并核对重复字段类型只生成一对哈希与等值 helper。
- 正式双宿主 CI 和当前候选的 Linux V3 证据待验。

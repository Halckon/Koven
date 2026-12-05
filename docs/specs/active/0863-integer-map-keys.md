# SPEC-0863：八种整数的 Map 键

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：核对整数 Hashable 约束及 Map 原生键时 · **唯一真源**：本切片的交付与验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | Phase 2、4、5 |
| 基点 | `fac039d0a2c704bb7c826bd9baa5fd0b50e54889` |
| 路线图 | [L1](../../roadmap/by-stage.md#p3-语言增量) |
| 语言规范 | [值语义能力](../../guide/03-types-generics.md#值语义能力)、[Map 键和值](../../guide/12-collections-destructuring.md#map--mutablemap-键值容器所有权规范) |

## 交付范围

前端的签名、表达式与单文件检查共用八种整数的内建 Hashable 准入。SSA Map 键接受有符号和
无符号的 8／16／32／64 位整数。Map 实际存储完整位宽，按完整位宽比较键。LLVM 对 64 位键使用
[MurmurHash3 fmix64](https://github.com/aappleby/smhasher/blob/master/src/MurmurHash3.cpp)，让高位参与桶索引。原有 Int、Boolean、Char、String
的哈希及条目顺序沿用现有实现。查询、覆盖、删除、rehash 和只读转换均使用原有操作合同。

## 历史验收

- 使用已有本机编译器复现 `MutableMap<Long, Int>` 的基线，单文件和项目检查均退出 1，
  在键类型上报告 L0161。准入与哈希所涉及的六个基线文件与本树 `HEAD` 逐字节一致。
- macOS arm64、LLVM 21.1.8 的 `cargo test --locked --offline -p lang-cli --test native_cli
  integer_map_keys::` 两项通过。单文件与项目均覆盖全部八种整数和真实构造、两类查询、覆盖、
  删除与 `consume()` 后的只读查询。ULong 独立用例分别用 60 个低半字相同、60 个高低半字镜像的键
  验证扩容后逐键查回。
- 用同一编译器在两种 CLI 入口检查 `K : Hashable` 实参与 `MutableMap<ULong, Int>` 签名，均退出 0；
  将键换成 `Float` 的反例均退出 1，在签名与构造两处报告 L0161。
- `cargo test --locked --offline -p lang-frontend --test type_map --
  unit_map_signatures_and_generic_bounds_accept_integer_keys map_key_must_be_hashable` 三项通过。独立审查
  核对了完整宽度存储、查找与 rehash 的共享路由。针对 60 个镜像键，容量 128 的起始桶分布由
  简单折叠试稿的 1 个增加到 49 个，桶分布按实际混合算法单独计算。
- 结构键、Unit/Range 键及跨宿主候选验收留在 L1 后续账本。

## 当前候选验收

- 固定 Linux x86_64 通过 `type_map` 全部 25 项，以及两项普通原生整数键用例。两种 CLI 入口均覆盖八种键宽及 ULong 扩容。
- 正式双宿主 CI 待验。

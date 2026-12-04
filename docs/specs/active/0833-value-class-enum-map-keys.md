# SPEC-0833：含 Copyable 枚举字段的值类 Map 键

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：维护值类 Map 键的枚举字段准入时 · **唯一真源**：本切片验收，语言语义以 Guide 为准

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2，复用既有 Phase 4、5 |
| 前置 Spec | [SPEC-0600](0600-structural-map-keys.md)、[SPEC-0821](0821-copyable-enum-map-keys.md)、[SPEC-0828](0828-copyable-enum-value-class-field.md) |
| 路线图 | [L1](../../roadmap/by-stage.md#p3-语言增量) |
| 语言规范 | [Guide 03 值语义能力](../../guide/03-types-generics.md#值语义能力) |

## 交付范围

值类键可直接包含非泛型 Copyable 枚举字段。该枚举各变体可无载荷，或直接携带既有可哈希的整数、Boolean、Char。值类键中的其他字段沿各自已启用的准入和所有权合同。签名、构造和泛型 Hashable 上界使用同一 Phase 2 查询。Map 键的标签和活动载荷使用现有 SSA 递归验证和 LLVM 结构比较。

MoveOnly 枚举字段以及跨 enum/value class 边界后再次交替的组合继续保留原准入边界。普通 `==` 另走值等值选择，此组合仍待 Phase 4 接入。

## 验收

- 对同一份可变 Map 输入，固定 macOS 编译器 `8550e158243a4800242c2e5c209cc54ab2381ca0f270c9d305abc7bdb9c45f90` 的单文件和项目 `check`、`run` 均报 L0161，主范围为键类型 `Key`。候选 `da641db13ba3ac2cd447867ac4370a840c36795541475dc771ef575d56da0989` 的四项检查通过。源码 SHA-256 为 `81db2325469cad5d945e245a39fe1b1fa25d233915a744bd228ca622d110a9a7`。
- macOS `type_map` 34 项通过，覆盖现有载荷的 Hashable 上界、签名与构造。原生结构键 8 项通过，覆盖两个入口、初始容量的实际桶冲突、不同标签和高半字载荷、覆盖、删除、扩容及只读移交。
- 固定 Linux x86_64 同样通过 34 项 Phase 2 类型回归及 8 项原生结构键回归。同一公开源码的单文件和项目 `check`、`run` 均退出 0，双流为空，与 macOS 逐项对账一致。正式候选 CI 与 Linux sanitizer 待验。

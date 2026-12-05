# SPEC-0829：含值类的 Copyable 枚举 Map 键

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：维护内联值类的 Copyable 枚举键时 · **唯一真源**：本切片验收，语言语义以 Guide 为准

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 候选基点 | `d51190a0866aa6cfe25fa4186ebf6603fd3d12e3` |
| 所属 Phase | 2，复用既有 Phase 4、5 |
| 前置 Spec | [SPEC-0821](0821-copyable-enum-map-keys.md)、[SPEC-0826](0826-enum-value-display-interpolation.md)、[SPEC-0827](0827-move-only-enum-value-map-keys.md) |
| 路线图 | [L1](../../roadmap/by-stage.md#p3-语言增量) |
| 语言规范 | [Guide 03 值语义能力](../../guide/03-types-generics.md#值语义能力) |

## 合同

Phase 2 Hashable 准入接纳已有内联布局的非泛型 Copyable 枚举键。其非泛型 Copyable 值类
载荷须由现有可哈希的整数、Boolean、Char 或整数 Range 叶字段构成。标签、活动字段、
Range 空序列归一与同型值比较复用原 Map 实现。MoveOnly 枚举的准入仍沿 SPEC-0827 实现。
更深的交替载荷、泛型和不具备现有 Map 哈希支持的叶类型仍由各自边界核验。

## 验收

- 固定 Linux 基线在历史原样键和整数 Range 专项键的双入口仅报 L0161。相同布局的非 Map
  构造与活动字段读取已可运行。
- macOS arm64 候选前端 31 项、后端 3 项、原生 CLI 11 项通过。两份原样 Map 入口分别输出
  `nested value fields` 及 `nested range keys`，非叶载荷继续报 L0161。既有 String 析构、
  MoveOnly 混合键、空载荷和 Range 对照通过。
- 联合候选的固定 Linux 两项原生测试通过。两份正例与非叶拒例的双入口命令结果、源码摘要与
  macOS 逐条一致。正式双宿主 CI 与 Linux sanitizer 待验。

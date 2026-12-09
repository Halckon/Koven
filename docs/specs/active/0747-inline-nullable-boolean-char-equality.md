# SPEC-0747：内建 Boolean 和 Char 的可空等值

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：核对内联可空 Boolean 和 Char 的原生等值 · **唯一真源**：本切片实现与验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4 |
| 本轮基点 | 联合树 `bbd3bb3cbff00421a218077e0cb6f480628d896b`（未提交的本地候选树，无法直接检出；本账本随交付提交 [`86839206bf`](https://github.com/Halckon/Koven/commit/86839206bf6b16629a5d39d119d3bffa966ee109) 入库） |
| 路线图 | [L1](../../roadmap/by-stage.md#p3-语言增量) |
| 前置 Spec | [SPEC-0815](0815-inline-nullable-integer-equality.md) |
| 语言规范 | [Guide 03 值语义能力](../../guide/03-types-generics.md#值语义能力) |
| 布局依据 | [ADR-0033](../../adr/accepted/0033-inline-nullable-representation.md) |

## 交付范围

`Boolean?`、`Char?` 各支持与同型可空值及非空值比较，包含左右两种位置与 `==`、`!=`。
沿用既有带标记布局及到可空类型的适配。左右操作数按源码顺序各求值一次，左侧绑定采用已有快照。
普通内联比较先判定双方是否有值，双缺位相等，一侧缺位不等。双方都有值时比较 `i1` Boolean 或
完整的 `i32` Char 载荷。`!=` 反转等值结果。

## 历史验收

以下回执来自 `b8fd9bcd5157ac9d7091819ff96159434fa155bb` 上的历史 v1 合流，与本轮回放基点分开记录。

- 冻结 0743 macOS CLI 的七份输入均通过两入口类型检查，十四次原生运行返回 `UnsupportedNode`
  或 `InvalidModel`。同样的 Float 和 Double 左可空、右可空、两侧可空对照在普通单文件入口均通过。
  红证回执 SHA-256 为 `53719bad21570c2798d4b641a6e3ce927c1c434ab155ee2fbafd6d22a39864b0`。
- macOS arm64 / LLVM 21.1.8 的定向 CLI 回归通过。涵盖可空状态、Char 高位、操作数求值顺序、
  右侧提前退出和左侧快照。冻结 CLI 的六份最小输入、完整回归和 Map 查找对照均通过两种入口，
  十六次执行 stdout 逐字节符合预期，均退出 0 且 stderr 为空。回执 SHA-256 为
  `797922ca282ff1f01dda945adc2f8c0169416f5b255059da87dfbf10accd8a86`。
- 相邻浮点对照在修订前后的 macOS CLI 上逐字节一致，验证混合比较的正负零、NaN、缺位及求值顺序。
  修订后另外验证了 `Nothing?` 表达式与两种可空内建类型在比较中的两侧位置及求值次数。对照回执
  SHA-256 为 `2be028b3bc0b14e3ba24972acfe2de0d819bb4f93e2da411a5c21b5839ffc053`。
- macOS 的 `nullable_boolean_char_equality_uses_the_declared_inline_payloads_in_both_routes` 通过。
  Refine 与 Compatibility 均验证操作数使用同一声明类型的带标记内联布局；LLVM 在双方有值的分支
  提取两侧载荷，分别使用 `icmp eq i1` 与 `icmp eq i32`。macOS 的 `lang-codegen --lib` Clippy（`-D warnings`）通过。
- 与 `0749` 联合构建的固定 Linux 候选通过相同八份输入。十六组源码 SHA、check/run 退出状态
  及 stdout/stderr 字节与冻结的 macOS CLI 完全相同。Linux 回执 SHA-256 为
  `020a5da7af7f71269e4c4bcd0b3b52eb323bddcf96b94b3210840834f8bc9884`，配对回执为
  `935d5a3f6294fbacb97f64d0dc893155ce6b4f767286efe0f75386708de2010c`。

## 本轮验收

- 固定 Linux x86_64 编译器（测试树 `2c7d55c32febe728e66ae5404062e907e671cb24`（未提交的本地候选树，无法直接检出；本账本随交付提交 [`86839206bf`](https://github.com/Halckon/Koven/commit/86839206bf6b16629a5d39d119d3bffa966ee109) 入库））复现缺口。
  七份输入在单文件和项目入口均通过类型检查，十四次原生运行均报告
  `UnsupportedNode` 或 `InvalidModel`。本轮红证回执 SHA-256 为
  `088c26707ca57553c6e1c67f49354862013c3653fdf8633c8d1879ca16eb7581`。
- 复跑历史 macOS arm64 编译器通过上述八份输入的十六次原生运行，与历史成功回执逐字节一致。
- 当前合流树在固定 Linux 两入口运行八份输入，十六次均退出 0，stdout 与预期逐字节一致。
  回执 SHA-256 为 `1e00bddb613f7a76d55e374174107615e52b63d06ab938c61b90e9c271b5fff8`。
  定向原生回归共四项，包含三项既有可空整数对照。SSA/LLVM 定向回归三项通过。
  本片分别在 Refine 与 Compatibility 核对两侧的存在标记和实际载荷尺寸，既有浮点与整数对照保持。
  正式双宿主 CI 待验。

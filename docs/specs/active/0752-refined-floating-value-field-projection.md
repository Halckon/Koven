# SPEC-0752：Copyable 值类的 Float 与 Double 字段投影

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：维护 Copyable 值类的浮点字段读时 · **唯一真源**：本切片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4 |
| 移植基点 | 候选树 `6200db81a1aeb6af9f8046fc241e5701294833d6`（未提交的本地候选树，无法直接检出；本账本随交付提交 [`86839206bf`](https://github.com/Halckon/Koven/commit/86839206bf6b16629a5d39d119d3bffa966ee109) 入库），主干 `447d6439da62600cf7390fe32ea5dbc234145596` |
| 路线图 | [N05](../../roadmap/by-stage.md#p2-补齐现有-guide-能力) |
| 语言规范 | [Guide 08 值类成员](../../guide/08-class-family-members.md)与[Guide 11 条件 Copyable](../../guide/11-copyability-layout-construction.md#条件-copyable布局与结构化解构) |

## 交付范围

Refine 从既有的字段事实中读取 Copyable 值类声明的 `Float` 和 `Double` 字段，按声明索引
沿用 `Float32` 和 `Float64`。具名的自有值使用聚合投影。共享 Borrow 通过现有字段 loan
读取，复制完成即结束该子 loan。范围限于满足现有布局准入的 Copyable 值类。

## 验收账本

- 历史基点为 `b8fd9bcd5157ac9d7091819ff96159434fa155bb`。旧补丁 SHA-256
  `849d98b40a8996ca9a66f1f6d8bc1d714a518929e2e059de985ba72f685f827b`。
  当时用已接通的浮点容器元素复合赋值进入 Refine。四份浮点字段用例在原生阶段报
  `UnsupportedNode`，读取同一容器元素及读取 Char 字段的两个对照通过。
- 历史六份相同源码在 macOS arm64、Linux x86_64 各同时通过单文件和项目入口，共十二对。
  收据 SHA-256 分别为
  `e6ed0fbe0019b2ae9c4b530fa9f3e14467526601689ff71cc6ece4ff98e7ab43` 和
  `8fae41cb1439244d57173c42fb17ea154506ee28b25d1078b276bed239889e5e`。
  历史借入字段样本源码 SHA-256 为
  `951beb963573fde193afaaf724eb442b81c20e0c56689bcb8261fb80c4a71406`，
  在 macOS 两入口由原生 `UnsupportedNode` 转为精确成功。
- 当前移植用已接通的可空浮点等值组合覆盖 Refine。定向 SSA 用例
  `floating_value_class_fields_use_their_declared_refined_projection_layouts` 检查 Float32
  聚合投影、Float64 字段 loan 读取及子 loan 结束，并验证 LLVM。
  `native_copyable_floating_field_projection_preserves_width_and_borrowed_reads`
  核对单文件及项目的 Float 舍入、Double 精度、负零、NaN 和重复共享读取。
- 固定 Linux x86_64 的定向原生回归通过，单文件和项目均保留声明位宽及共享字段读取。
- 固定 Linux 的定向 SSA 回归通过，核对 Float32 聚合投影、Float64 的共享字段读取、子 loan 结束和 LLVM。
  正式双宿主 CI 待验。原始验收语料和通过数沿用候选基点。

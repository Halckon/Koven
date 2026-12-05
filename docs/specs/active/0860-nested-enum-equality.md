# SPEC-0860：嵌套 Copyable 枚举的结构等值

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：核对嵌套枚举的原生等值时 · **唯一真源**：本切片的交付与验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | Phase 4–5 |
| 基点 | `fac039d0a2c704bb7c826bd9baa5fd0b50e54889` |
| 前置 Spec | [SPEC-0731](0731-public-text-segmentation.md)、[SPEC-0836](0836-inline-value-payload-equality.md) |
| 路线图 | [L1](../../roadmap/by-stage.md#p3-语言增量) |
| 语言规范 | [值语义能力](../../guide/03-types-generics.md#值语义能力) |

## 当前恢复范围

Phase 4 从已经具体化的 Copyable 枚举布局规划比较。左右标签均命中同一变体才按声明
顺序读取活动字段。字段为具体 Copyable 枚举时复用同一逻辑，子比较成功才继续外层兄弟字段。
一个根枚举比较中，同一具体枚举布局只展开一次，以约束为各选择树复制比较分支的增长。
直接浮点和 MoveOnly 载荷保持现行后端准入。值类字段既有 IEEE 路径保留。

## 历史切片

复用 SPEC-0589 的有限 Copyable 枚举布局，为每个具体 case 的字段建立递归等值计划。
每次根枚举比较最多内联一次同一具体枚举布局，Refine 在布局回边或复访时报告 `UnsupportedNode`，
避免互斥变体反复内联同一布局时生成指数规模的 CFG。每层先检查两个 tag，在相同 tag 的活动
分支按声明顺序读取字段并短路比较。Boolean、整数与 IEEE 浮点字段沿用已有标量行为。
共享比较代码、结构哈希、MoveOnly 与 Unit 载荷等值留给后续切片。

### 历史验收

- 同源基线使用已验收的 0589 编译器，真实 `Result<Long, ParseError>` 等值用例经 `kovenc check`
  成功，`kovenc build` 退出 2 并报告 `UnsupportedNode`。
- macOS arm64、LLVM 21.1.8 上运行 `cargo test --locked --offline -p lang-cli --test native_cli
  enum_equality::`，6 项通过。双入口覆盖真实 ParseError 的同 tag 异字段、异 tag、不同子布局和
  子比较成功后继续比较外层字段。复访布局对照通过 `check`，无比较版本可构建，加入比较后退出 2、
  报告 `UnsupportedNode` 且不产生可执行文件。标量、浮点和循环既有回归均通过。
- 独立复审检查了逐层 tag 守卫、Copyable 载荷读取、短路 CFG 和每布局的函数入口临时槽。
- 双宿主 CI 待验。

## 当前重放验收

父候选的 922 字节 `Result<Long, ParseError>` 源码以两入口通过 `check`，原生为
`UnsupportedNode`。恢复后同一源码在两个宿主的两个入口输出 `nested parse error equality`。
Linux 原生测试首轮 11 项全绿。macOS 首轮 10 项通过，负例对照重用了控制组的 dSYM 输出路径。
为控制组与比较组分设输出路径后，两宿主定向负例均通过。
外层兄弟字段、长整数高位、内外标签、重复布局、直接 Float 与 MoveOnly 载荷均有对照。

macOS 定向 SSA 验收通过，核对两个正标签分支支配载荷读取。

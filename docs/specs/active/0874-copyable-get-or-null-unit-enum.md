# SPEC-0874：顺序容器 getOrNull 的 Unit 与 Copyable 枚举

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：维护顺序容器的显式可空载荷时 · **唯一真源**：本片交付与验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | Phase 4 |
| 基点 | `7f7739a7e13898bdbf1e2105f2344402bd047713`，父候选树 `571249a5b449ce3dccec72b2489426a3a48d6f59`（未提交的本地候选树，无法直接检出；本账本随交付提交 [`45168d116c`](https://github.com/Halckon/Koven/commit/45168d116c946173f0298fb7a85c1c28bec4a5f2) 入库） |
| 路线图 | L20 |
| 前置 Spec | [SPEC-0873](0873-copyable-container-get-or-null.md) |
| 表示合同 | [ADR-0033](../../adr/accepted/0033-inline-nullable-representation.md) |

## 交付

`getOrNull` 复用内联可空值的显式 presence tag，交付零大小 `Unit` 和现有布局已支持的
Copyable 枚举。`Unit?` 的载荷保持零大小，枚举的判别值和活跃 case 载荷沿用原布局。
顺序容器构造先完成 Unit 元素的表达式，再在需要存储值时物化该元素。具名与临时判空复用
已有的 nullable 指令和控制流。越界仍在形成元素 place 之前交付 `null`。

### 整数 Range

`IntRange` 和 `LongRange` 的查询结果沿用 Range 值布局及显式存在标记。已规划实例的查询描述符
在映射函数签名和表达式前登记结果身份。已有同型 Map 查询时，两类查询共用其结果布局。
容器元素若已可空，命中 null 和越界仍以单层可空值交付。

## 验收

历史合流候选的对照编译器对两条回归和 SPEC-0873 的两条原始见证均通过 `check`。这四份源码的
单文件 `run` 退出 2，项目 `run` 退出 1，均报告原生 lowering 失败。

macOS arm64 使用 Rust 1.96.0、LLVM 21.1.8 运行 `cargo test --offline -p lang-cli --test
native_cli container_get_or_null_copyable_nullable`，两项通过。每项从单文件和 rooted project
构建并运行二进制，验证结果、输出和空 stderr。Unit 覆盖构造副作用、具名命中、负下标、上界
和空 `MutableList`。枚举覆盖零判别值 case、带 Int 载荷的 case、负下标和上界。
以同次构建的编译器通过公共 `check` 和 `run` 重跑两条新回归、两条原始见证及三条 SPEC-0873
既有 native 样例。七份源码的十四个布局均执行成功，stdout 匹配各自期望，stderr 为空。
另用两份源码验证 Copyable 泛型实例和已有可空元素，两种布局均通过。

当前候选在 macOS arm64 与固定 Linux x86_64 各通过两项原生回归，均包含单文件与项目入口。
枚举用例保持原查询下标和越界结果，判空后以普通枚举参数检查零标签与 Int 载荷。
直接对可空枚举做 `when` 仍报告 Phase 4 UnsupportedNode。正式双宿主 CI 待验。

基于主干 `af431033` 的候选在固定 Linux 对照中，原样 Range 查询和可空返回样例的两入口均通过
`check`，原生均报 `UnsupportedNode`。预登记后两条两入口原生回归通过，覆盖独立 LongRange、
共享 Map 布局的 IntRange、显式返回类型及查询前的 null 分支。原样查询公开入口均输出
`range results\n`，可空元素另以同源公开入口覆盖命中值、命中 null 与越界。
无查询生产者的独立可空 Range 参数和局部声明仍走既有边界。36 份普通 Range 布局和 8 个
独立可空拒绝在既有 SSA／LLVM 回归中全部符合期望。

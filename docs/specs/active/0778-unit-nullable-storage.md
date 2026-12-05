# SPEC-0778：Unit 的可空存储交付

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：维护零大小可空载荷的初始化与返回 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4 |
| 当前基点 | `312e70f0f913411436398a7e7a0d971c53778156` 的 v1 合流树 |
| 历史基点 | `bed6b7d4809d0565b0db8af14f097cae179dd818` 的 v1 合流候选 |
| 路线图 | [N03](../../roadmap/by-stage.md#p2-补齐现有-guide-能力) |
| 前置 Spec | [SPEC-0874](0874-copyable-get-or-null-unit-enum.md) |
| 语言规范 | [Guide 09](../../guide/09-nullability-errors.md) |

## 交付

可空局部初始化、函数表达式体和显式返回在源码类型是 `Unit` 且期望类型是 `Unit?` 时，
先按源码顺序求值一次，再复用零大小 `Unit` 的物化逻辑和既有可空适配设置存在位。
显式 null 沿既有路径交付缺项。函数调用效果、局部调试绑定与退出清理沿原链路执行。

具名 `Unit?` 可交给已有的 `Result<Unit?, String>` 构造并观察 Ok 的存在位。
后缀传播与把裸 `Unit` 直接作为构造实参交付由后继 Spec 验收。

## 验收

- 历史 macOS 基线中，具名局部初始化、表达式体和显式返回的三份输入均通过双入口类型检查。
  具名局部初始化在原生阶段报 InvalidModel，两个返回形态报 MissingFact。十二条回执
  SHA-256 为 `8e84a6b57405721f36497736c121f03cb29cd728f2f5fb3c2584814d9dbcd45b`。
- 历史候选的上述三份输入及一份具名可空 Result 存储输入在两个入口通过。macOS 的 16 条命令
  回执 SHA-256 为 `61614b6999af00fdd22b6e0f15fc23915f12d1023b95c21d8bbbadc4a251ffc0`。
  固定 Linux 的 16 条同源命令与 macOS 的输入、状态和输出逐条一致，回执
  SHA-256 为 `f055c469795bc69f094c63edb572ff090e96f13f185f660034e59a043121b93a`。
- 当前合流复验使用 `implicit_unit_storage_preserves_presence_and_evaluates_the_source_once`
  检查双入口存在位、单次求值、显式空值及普通 Unit 裸返回。当前合流原生回归及正式双宿主 CI 待验。

## 当前候选验证

当前候选的原样 Unit 存储对照在固定 Linux 基线两入口均通过 check、原生均失败。修复后
原样双入口逐字节输出局部初始化、表达式返回和显式返回的三项副作用，普通 Unit 的提前及正常返回保持。

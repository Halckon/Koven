# SPEC-0943：条件消费前的资源获取与可失败借用观察

> **性质**：实现合同与验收账本 · **状态**：in-progress · **读取时机**：维护 Unit 条件资源来源、借用结束及错误退出时 · **唯一真源**：本有界切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2（Unit 所有权），4（SSA Refine） |
| 语言规范 | [Guide Result](../../guide/09-nullability-errors.md)、[Guide 所有权](../../guide/10-ownership-borrowing-drop.md) |
| 前置 Spec | [SPEC-0932](0932-refine-result-class-and-field-reborrow.md)、[SPEC-0933](0933-conditional-resource-result-propagation.md) |
| 语言语义变更 | 否 |

## 范围与边界

C1 在一个已认证的调用方内跟踪同一资源。既有条件消费支持扩展到含资源的 MoveOnly value class；Refine 以实际聚合类型的内部可空载体表示合流处是否仍持有资源，不改变源码类型或 ABI。错误载荷除既有形态外，覆盖已验证的 Copyable 枚举与非泛型、非资源的 MoveOnly class，不做任意错误转换。

对静态 companion 获取，按来源、声明和实际调用目标核对唯一成员。Copyable 请求的 Borrow 形参只接纳已证明的直接构造或精确绑定；拥有式请求、字段替代不能借此放行。允许在条件消费前对同一根完成一次已核对的同步观察；若为可失败借用成员，必须记录借用结束和该次 `?` 的错误出口。保留分支可显式给出，也可取实际的隐式边。

| 路径 | 必须满足 |
|---|---|
| 获取失败 | 不形成成功载荷，不释放尚未取得的资源 |
| 观察失败 | 结束借用，释放仍持有的资源一次，传播观察错误 |
| 未消费 | 正常合流，按词法清理释放一次 |
| 消费成功或失败 | 所有权已经交付，调用方不再析构；失败传播原错误，合流后复用仍报 L0131 |

直接请求允许由同源、按声明顺序求值的非泛型 Copyable value class 与枚举载荷构成。每层核对真实构造目标、字段、形参和类型；叶子限整数或布尔字面量、未标记的布尔形参。拒绝任意调用、投影和需要额外清理的节点。

保留单文件与已认证的用户双源项目合同。另允许一个或两个显式用户源的项目，使用宿主追加的标准源中定义的资源：唯一用户调用方、单列、消费端带 `?`，资源声明与对应的拥有式成员须绑定到同一标准源。名称、包名和路径不能授权；不得据此移出 `when` 窄化后的 Result 载荷，也不放开一般多源项目。不改 Socket 实现、运行时、IO 或 Guide。

## 验收与交付

2026-12-12 的 Linux 组合输入为 main `7ad3f5b2` 上的 #824 与 #823 编译器改动加 C1 增量。4,538 个文件的清单 SHA-256 为 `bfe2024a55a9bc239967aac55dba0e65b877ab9d350935171b1668e1fb02318c`。

| 定向命令 | 组合输入结果 |
|---|---|
| `cargo test -p lang-cli --test project_cli conditional_resource::` | 12/12，含原有条件资源对照、请求拒绝及隐式保留边 |
| `cargo test -p lang-cli --test native_cli conditional_resource_fallible_member_observation` | 2/2，单文件及双源项目核对四种出口的输出、析构顺序与移动后拒绝 |

以上不是主干合入或双平台 CI 证据。待 #824、#823 均合入后，核对两个落点及最新主干的实际差异，只交付未合入增量；另记交付候选的 Linux、macOS 和 CI 结果。

### 2026-12-13 标准资源与嵌套请求

基于 main `aa33e311` 的 macOS 默认 CLI 定向验证：`cargo test -p lang-cli --test native_cli conditional_resource` 对应 5 项分别通过（同名路径对照修正后单项重跑），`cargo test -p lang-cli --test project_cli conditional_resource::` 12/12。真实标准资源在两个入口均能于显式消费、词法释放后重新绑定同一端口；可观察析构顺序和消费错误由可控资源对照验证。另以默认 `check` 确认条件消费后再次使用报 L0131、窄化后移出载荷仍 deferred，双用户源项目可调用标准资源、第三个用户源不准入。不是原始 NET0 语料复测或 Linux、CI 证据。

基于 main `8c7993330` 的 C1 独立候选，macOS 默认 `run` 的原始形参传入用例在单文件和项目入口均输出两行 `join`；项目移后复用仍报 L0131。另一个 `when` 用例在消费活动 `Result.success` 时仍缺所有权产物，单独登记，不属于此切片。

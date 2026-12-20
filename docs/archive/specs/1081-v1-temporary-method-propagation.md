# SPEC-1081：临时接收者的共享方法实参传播

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：核对临时类接收者与提前退出之间的清理次序时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 本地合流基点 | `2ffd9d1012a25434322e360452fd8fe5fa3e8d61`，复用 [SPEC-1065](../../archive/specs/1065-v1-method-result-arguments.md) |
| 所属 Phase | 3、4、5 |
| 路线图 | [N08](../../roadmap/by-stage.md) |
| 规范 | [Guide 07](../../guide/07-calls-lambdas-closures.md)、[Guide 08](../../guide/08-class-family-members.md)、[Guide 09](../../guide/09-nullability-errors.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md) |

## 范围

沿用 SPEC-1065 的静态派发和求值规则。普通类临时值作为共享方法接收者时，
支持前序或后续 String 实参经 `?` 成功借入或失败返回。聚焦既有构造与借用规则，
不改变前端语义，不放开未证明的异步、可变或逃逸借用。

## 实现

[接收者退出观测](../../../crates/lang-frontend/src/ownership_checking/compilation_unit/dataflow/drop_planner/receiver_loan_end.rs)
核对普通类、共享接收者、自有结果和静态调用身份。临时接收者必须与完整表达式的自有临时值相同。
[清理遍历](../../../crates/lang-frontend/src/ownership_checking/compilation_unit/dataflow/drop_planner/iteration.rs)
在 `?` 失败边移除待定接收者借用时记录调用身份。成功边从同一调用退休的真实接收者借用
获得正常完成记录。没有传播退出的临时方法保持原有观测范围。
[Refine](../../../crates/lang-codegen/src/ssa/refine/single_receiver_facts.rs)
按临时值身份找到内层方法，核对同一调用、同一退出点的实际借用结束和同一接收者的正常返回。
外层实参的源码范围包含内层接收者时，仍按内层接收者自身的借用和析构事实处理。
[正常清理](../../../crates/lang-codegen/src/ssa/refine/build.rs)在调用或二元操作数完成时，
按已执行的临时值析构事实移除同槽别名。传播失败边不移除成功边的槽位。
[直接调用](../../../crates/lang-frontend/src/ownership_checking/compilation_unit/dataflow/drop_planner/call_loan_end.rs)
的前序实参若是分组 String 常量，按内层物化身份核对实际借用结束动作。

## 验收

双入口以相同源码复现，核对正常结果、首项与后项错误、参数分组和命名次序。
临时接收者与参数只求值一次，失败时不派发、不计算后缀，正确结束借用并恰好清理一次；
保留具名接收者和直接函数的既有行为及借用冲突诊断。记录仍未支持的形态。

### 本机证据

macOS arm64，Rust 1.96.0，LLVM 21.1.8。单文件和项目复用
[原生用例](../../../crates/lang-cli/tests/native_cli/propagation_operands.rs)的同一份临时接收者输入。
首个样本 SHA-256 为 `932f23804d67dcda8d09ddcd2807c2620d2700e40b4a2c11bd9372b7db69d40d`。
修改前两个入口均通过 `check`，`run` 分别以 2 和 1 退出，报告 `UnsupportedNode`。
前端预期两条传播退出，实际没有记录。内层方法派发后保留分组别名的回归也先复现
`UnsupportedNode`，对应分组接收者、分组常量和分组实参的联合样本 SHA-256 为
`fc286ab331b0b1db1770314e88bd8bda277aa49eaa1063e4945fd47bc4bf3e63`。

| 验收项 | 测试目标或过滤器 | 实测结果 |
|---|---|---|
| 传播退出与正常清理 | [builtin_result](../../../crates/lang-frontend/tests/builtin_result.rs) | 合流复验 17 项通过，含分组字符串常量借用先于内层持有者结束。确认接收者、前序字符串和未消费的载体按路径清理，嵌套的内外调用各有记录，已完成的同类调用未被纳入。 |
| 接收者和借用边界 | `unit_direct_call_loan_ends`、`ownership_two_phase_borrows` | 365、19 项通过。保留显式跳转、无传播调用、参数借用和独占预留等原有边界。 |
| 单文件与项目的原生构建执行 | `native_cli` 的 `propagation_operands` | 7 项通过。按字节核对求值、逆序命名交付、成功派发和外层资源析构。嵌套用例中，第二项失败依次析构内外接收者。第三项失败时内层已派发并析构，只清理外层。 |
| 同源双入口复查 | `kovenc check`、`kovenc run` | 构造器、工厂、普通尾项、嵌套接收者带和不带括号 5 组共 20 次通过。失败返回原错误，不再求值后缀。 |
| 借用冲突与拒绝边界 | 两入口 `kovenc check` | 活动借用期间移动具名接收者报 `L0135`，临时接收者调用 `inout` 方法报 `L0134`，共 4 次核对主范围。 |

本机 Cargo 使用 `-j2`，为控制内存，前端套件和原生回归使用 `--test-threads=2`。
后续实参中的显式条件 `return` 与前序共享字符串借用组合仍为两个入口检查通过、
原生 `UnsupportedNode`，未纳入本片。未在本机运行全量测试或 Linux 验证。

## 合流复核

- 独立复核发现内层普通函数与拼接的分组 String 已完成析构，外层实参继续传播时仍报
  UnsupportedNode。复用实际清理点的持有槽后，两份原例及对应的无分组对照均正常运行。
- 组合回归另发现直接函数先接收分组常量、再执行 `?` 时缺少前序借用结束记录。
  只在实际传播退出点检查已完成的共享 String 常量借用。新增直接函数和拼接样例在
  `native_cli` 的 `method_propagation_` 组通过，覆盖内层未派发、内层已完成且外层失败和全部成功。

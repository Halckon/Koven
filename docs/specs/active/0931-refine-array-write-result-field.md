# SPEC-0931：借入数组写入与活动 Result 字段的 Refine 支持

> **性质**：实现合同与验收账本 · **状态**：in-progress · **读取时机**：维护 Unit SSA 的顺序容器写入与 Result 活动载荷字段路径时 · **唯一真源**：本实现切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4（Unit → typed SSA Refine） |
| 语言规范 | [Guide 所有权](../../guide/10-ownership-borrowing-drop.md)、[Guide Result](../../guide/09-nullability-errors.md#resultt-e-与-postfix-) |
| 前置 Spec | [SPEC-0358](../../archive/specs/0358-refine-assignment-inout.md)、[SPEC-0824](0824-result-payload-display-interpolation.md) |
| 语言语义变更 | 否 |

## 范围

在普通 Unit 入口消费已检查的类型和所有权事实，使下列两个既有合法形态进入同一 Refine 管线，不增加结构专用回退：

- 精确的 `inout Array<Int>` 或 `inout Array<UByte>` 形参元素赋值。左侧下标先求值，右侧改变下标绑定时仍使用原值；任一操作数不正常完成则不投影、不写入。正常边投影实际调用方数组，复用元素独占子借用、`LoanMutate`，只结束子借用。
- 自有具名局部 `Result` 精确缩窄至活动 `Err` 后，读取名义 class 载荷的字段。复用既有活动载荷认证与投影；先结束字段借用，再结束载荷借用。`Ok` 分支不得访问 `error`。

不涉及条件资源清理、消费式关闭、Socket runtime、IO2、Guide 更新或更宽的泛型/临时值/所有权形态。

## 验收

| 验收项 | 定向命令（默认配置） | 本地结果 |
|---|---|---|
| 数组元素写入、原下标快照、提前返回 | `cargo test -p lang-cli --test project_cli inout_array_assignment` | macOS 1/1，单文件与双文件项目都有行为断言 |
| 借用关系与不生成写入的终止边 | `cargo test -p lang-codegen --lib inout_array_assignment` | macOS 1/1 |
| 活动 `Err` 字段读取与错误分支诊断 | `cargo test -p lang-cli --test project_cli result_error_field` | macOS 2/2，单文件与双文件项目 |
| 借用结束顺序 | `cargo test -p lang-codegen --lib result_error_field` | macOS 1/1 |
| 主干合并候选的双平台 CI | GitHub Actions | 待跑 |

本地共同基线为 `1ad8756c`；门禁未运行前不据此声称 Linux、正式发布或完整 NET0 通过。

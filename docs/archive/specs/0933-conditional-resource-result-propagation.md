# SPEC-0933：条件分支消费资源接收者及 Result 错误退出

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：维护 Unit 的条件资源清理或 Refine 的早退清理时 · **唯一真源**：本有界交付

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | 2（Unit 所有权），4（SSA Refine） |
| 语言规范 | [Guide Result](../../guide/09-nullability-errors.md)、[Guide 所有权](../../guide/10-ownership-borrowing-drop.md) |
| 前置 Spec | [SPEC-0341](../../specs/active/0341-shared-lowering-core.md)、[SPEC-0862](0862-result-propagation-native.md) |
| 语言语义变更 | 否 |

## 范围

在普通 Unit → Refine 中识别一侧条件分支调用消费式 `own` 成员、另一侧保留原 owner 的已有资源清理形态。首片覆盖无额外实参的 `Unit` 调用，以及同一内建 `Result<Unit, Int>` 载体的直接 `?` 传播（无实参或一个同线程 Boolean 实参）。Err 可保留一个其他词法资源；当前只接纳原资源先声明、其他资源后声明的两资源形态。

Unit 以调用 ID、显式根 receiver 与 Move 事实验证交付，不伪造按位置传参事实。Refine 复用现有 nullable owner carrier 和普通退出清理：已消费资源在错误边没有调用者析构；若错误边仍有其他资源，使用对应普通清理事实释放一次，再返回原错误载体。普通出口的未消费资源仍按既有顺序释放，合流后误用已移动资源仍拒绝。查找 receiver 事实复用同一源作用域的现有调用索引，缺失或重复均拒绝。

## 非目标

不改进程入口的 Return/ABI 合同，不扩展到任意实参、泛型结果转换、多个条件 owner、任意声明顺序或循环。不是 Socket runtime、真实 fd、IO2 或 Guide 启用。

## 验收

- `cargo test -p lang-cli --test project_cli conditional_resource::`：普通单文件和项目入口；覆盖跳过、Ok、Err、准确析构顺序及 L0131，保留既有 Unit 对照。
- `cargo test -p lang-frontend --lib ordinary_loan_region_index_visits_only_current_source_facts`：索引只遍历当前源事实，避免逐候选扫全表。
- 以 `459bba2bf` 为基线的独立 Linux 候选（不含 #816 或 #823）已通过 4 项原生 CLI 回归、1 项索引规模测试及 3 项原有前端证明回归。最后变更仅更新原测试对直接调用目标的精确匹配，不改已验证生产代码。待本 PR 合并候选的双平台 CI。

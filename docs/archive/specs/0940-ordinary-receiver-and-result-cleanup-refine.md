# SPEC-0940：普通借用接收者与具名 Result 清理的 Refine 路由

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：维护普通 Unit 的 Refine 准入时 · **唯一真源**：本有界交付

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | 4（SSA Refine） |
| 语言规范 | [Guide Result](../../guide/09-nullability-errors.md)、[Guide 所有权](../../guide/10-ownership-borrowing-drop.md) |
| 前置 Spec | [SPEC-0341](../../specs/active/0341-shared-lowering-core.md)、[SPEC-0862](0862-result-propagation-native.md) |
| 语言语义变更 | 否 |

## 范围

1. 表达式体函数可将一个具名资源类共享入参的既有 loan 交给已验证的无参 Borrow 成员调用，并返回 owned 标量。匹配原 Unit 调用与接收者事实；不额外创建、终止或清理父 loan。
2. 对具名不可变的 `Result<Unit, MoveOnly E>` 局部，只在精确的调用、类型、具名绑定以及单一无条件 `AfterStatement` 清理计划匹配时走 Refine。使用已有 local 和 Drop 发射器，不添第二套清理规则。

## 非目标

不启用裸 Result 表达式丢弃，不扩大任意调用 ABI 或借用逃逸；不改 Socket runtime、Guide 或已有明面语义。

## 验收

- `cargo test -p lang-codegen --lib c5_`：普通单文件与项目输入；证明 Refine 实际路由、父 loan 身份与原样转发、两个具名 owner 各自唯一的调用后清理、SSA verifier 与 LLVM 渲染。
- `cargo test -p lang-cli --test project_cli c5_`：双入口检查调用和释放各执行一次、输出准确、stderr 为空。
- Linux 上述 2 项 SSA 与 2 项原生测试均通过；当前候选的 macOS/Linux 合入门禁另验。仅验证此有界范围。

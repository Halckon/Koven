# SPEC-0830：格式化活动 Result 的原错误字段

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：维护标准进程 Result 的错误显示时 · **唯一真源**：本切片验收，语言语义以 Guide 为准

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 候选基点 | `d51190a0866aa6cfe25fa4186ebf6603fd3d12e3` |
| 所属 Phase | 4、5 |
| 前置 Spec | [SPEC-0594](0594-nominal-result-display.md)、[SPEC-0825](0825-active-result-carrier-return.md) |
| 路线图 | [L21](../../roadmap/by-stage.md#p4-文本与-io) |
| 语言规范 | [Guide 13 程序与运行时](../../guide/13-program-runtime-standard-library.md) |

## 合同

在内建 `Result<Unit, E>` 的活动 Err 分支，显式 `toString()` 调用使用 Phase 3
已交付的精确接收者共享 loan。Phase 4 按活动 Err 的唯一字段身份验证投影，复用已有
带标签载荷 place 和共享字段借用。调用结束即结束 loan，分支按原清理顺序归还原载体，
进程入口继续格式化并销毁其中同一个错误值。适用已具备现有 Display 实现和布局的错误类。
更广的借用枚举判别及继续传递活动借用由各自合同验收。

## 验收

- 固定 Linux 基线，两入口均通过前端。仅归还载体的对照可运行，加入活动错误字段的
  formatter 后两入口原生均报 InvalidModel。
- 独立固定 Linux 候选的两个公开入口，Ok 完整退出且只打印已有守卫日志，Err 返回
  进程码 1、保留原错误 stderr 与格式化和析构顺序。固定 Linux 合流回执以同源代码
  验证分支直接归还和分支后归还。SSA 核对共享借用从原字段产生、在调用后唯一一次结束，
  且入口块未消耗或重建原载体。正式双宿主 CI 与 Linux sanitizer 待验。

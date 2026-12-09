# SPEC-0861：L21 的直接名义 Display 进程入口

> **性质**：实施合同与验收账本 · **状态**：in-progress · **读取时机**：核对标准 Result 入口的直接名义错误显示时 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 基点 | `9ffb63d766cabfa755d38098b565d8d33eedc2f5`，联合候选 tree `8fc0c7215d7f1b0a074c99f99e737d54b92bb68a`（未提交的本地候选树，无法直接检出；本账本随交付提交 [`45168d116c`](https://github.com/Halckon/Koven/commit/45168d116c946173f0298fb7a85c1c28bec4a5f2) 入库） |
| 所属 Phase | 2 的类型补全、4 的 formatter 实例规划、5 的原生包装 |
| 路线图 | [L21](../../roadmap/by-stage.md#p4-文本与-io) |
| 前置 Spec | [SPEC-0859](0859-result-process-entry.md) |
| 语言规范 | [Guide 13](../../guide/13-program-runtime-standard-library.md#conventional-main) |

## 实施范围

标准 `Result<Unit, E>` 的普通和常量进程入口可为直接实现可信 Display 的非泛型 `class` 选取
`toString`。选中入口后，以同一来源和现有派发规则补全 formatter 类型事实，重新验证类型和所有权。
普通单位的实例计划为该 formatter 增加一个真实实例根。既有 prepared 入口、源码调用、委托和泛型规划
沿用各自的准入条件。

原生包装只在活动 Err 分支以共享 receiver 传入载荷地址。formatter 返回独立 String 后，包装按字节报告
错误，释放该 String，再按活动 tag 释放原 carrier。成功分支正常退出 0，错误分支退出 1。

## 验证

- 旧 `fac039d0` 候选已在 macOS 验过直接类错误的真实格式化和析构。迁移范围收敛为该直接类，
  以新基点定向测试为准。
- 新 `native_cli` 用例分别构建并直接执行两种入口的 Ok 与 Err。合并输出管道核对一次 formatter，
  UTF-8 与内嵌 NUL 的错误字节，以及先报告后析构。Ok 输出只含成功表达式的求值结果。
  macOS arm64 与固定 Linux x86_64 各通过 4 项，涵盖该用例及现行 String 入口三个回归。正式双宿主候选 CI 待验。

## 第二候选：直接 Copyable 枚举错误

候选增加直接实现可信 Display 的非泛型 Copyable enum。进程包装仍要求 `Result<Unit, E>`，并以
活动 Err 的精确共享接收者 ABI 调用 formatter。报告错误后释放 formatter 返回的 String；只有
MoveOnly carrier 需要载体析构。Ok 退出 0 且不调用 formatter，Err 退出 1。

`process_result_copyable_enum_display_uses_the_err_tag_in_both_entries` 在 macOS arm64 与固定 Linux
x86_64 各通过一项，包含两入口的 Ok 与 Err。测试记录外层标签及 formatter 调用次数。
原 `text_log_summary` 的 `AppError.BadLine` 持有 String，其 MoveOnly 枚举显示路径继续单独验收。

## 直接 MoveOnly 枚举错误

对有确定复制能力和现有原生布局的非泛型枚举，进程入口复用同一 formatter 的共享借用 ABI。
Err 报告错误后，既有活动标签析构只释放当前 case 的拥有字段。新增双入口对照覆盖拥有字段的
Err、没有拥有字段的 Err 和 Ok。macOS arm64 与固定 Linux x86_64 各通过新增的一项回归。
两宿主的修订版 `text_log_summary` 单文件与项目入口均通过前端检查，构建和运行首报
Phase 4 UnsupportedNode。依赖借用枚举 `when (this)` 及其字段访问的 formatter 仍待原生验收。

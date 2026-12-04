# SPEC-0746：活动 Result 字符串字段的显式复制

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：核对活动 String 字段的显式复制 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 基点 | `736d80353503ffa6a0e1d02b987bc7ebd10d7d10` |
| 历史双宿主基点 | `4b5ba1a1c1ab3b9361ec3fa9cb78f9ecaa87f001` |
| 所属 Phase | 4 |
| 路线图 | [L5](../../roadmap/by-stage.md#p4-文本与-io) |
| 前置 Spec | [SPEC-0236](../../archive/specs/0236-explicit-string-clone.md)、[SPEC-0371](../../archive/specs/0371-refine-integer-range-text.md) |
| 语言规范 | [Guide 13 的 String 封闭操作](../../guide/13-program-runtime-standard-library.md#封闭的最小操作) |

## 交付

`String.clone()` 接受具名拥有型枚举的活动 String 字段。Refine 核对既有字段和变体信息，从原字段
建立共享借用，执行 `StringClone` 并结束本次借用。源载体随后仍可读取，复制的 String 有独立所有权。
编译器绑定的 String Display 转换沿同一复制路径。

## 历史验收

| 验收项 | 测试目标或过滤器 | 实际结果 |
|---|---|---|
| 原候选回归预期 | 两公开入口的独立回归 | 输入 SHA-256 为 `64724c6fd9a21e1b67e1eb19a67bafdb0df544aa6fa9c53d7e47aabd17f9f109`。此前合流 macOS 与固定 Linux 对该输入的 6 条记录一致。完整合流 18 条回执 SHA-256 为 `70b074096f66ff924674c773de2bfee495405ee0d264db5527b47f3ab27d3c2b`，本次独立候选另行验收。 |
| 原生回归 | `tagged_result_error_clone_keeps_the_source_and_independent_bytes` | 独立 macOS 基线通过源码检查，原生构建报 `UnsupportedNode`。候选通过同一回归，核对原字段继续可读、复制值独立、空串和 UTF-8／NUL 字节。 |
| 双入口公开命令 | 同源复制、内建 Display 转换及原普通 class/value class 字段 | macOS 基线和独立候选各 18 条记录，SHA-256 分别为 `b740169d57a8c375bb9e435be84d8a6ad451698379b5421b3f7560602dd6e785` 与 `a1a29c740f26e1989fdd9ca6029f6d35730f400b247e9e0cd1baca0020e8880e`。普通字段两版输出一致；活动字段两入口转绿。同源复制的 6 条记录与此前双宿主回归预期逐项一致。 |
| SSA 与 LLVM | `tagged_string_clone_borrows_the_declared_active_payload` | 独立 macOS 候选通过。活动变体 1 的声明字段 1 建立共享借用，`StringClone` 使用该借用并在同块结束。SSA 验证与 LLVM 渲染通过。 |
| 工程门禁 | CLI build、Codegen 严格 Clippy、Rustfmt、差异检查和文档结构 | 独立 macOS 候选均通过。 |
| 固定 Linux | 原独立候选的两入口公开命令 | 18 条命令与 macOS 逐项一致，核对输入摘要、状态及 stdout/stderr。Linux 回执 SHA-256 为 `dbce85ebd1c2d8ea9a4ef7e9a0a9a7b865e9de52d03d8630b96dce910886da68`。 |
| 正式门禁 | 同提交双宿主 CI | 待验。 |

## 当前主干复验

- 在 macOS 从当前基点构建 CLI。活动字段克隆和内建 Display 对照在单文件和项目均通过 check，
  8 条原生 build/run 命令按预期报 UnsupportedNode。基线 12 条命令回执 SHA-256 为 `282f4de9d577fa39d616acbe243a73318a52f63ceaca00ab33f5da3af51ad008`。
- 迁移候选的两入口 18 条公开命令全部通过。活动字段、Display 转换、普通 class/value class 字段的
  输出符合历史预期。回执 SHA-256 为 `05c9daa9e4237829adaf4c3f9e0f93affdc2d97b0c8c9dbab5b89bb3677d6e2b`。
- 现行主干上的活动枚举 SSA 与 LLVM 定向回归通过 1 项。组合 0597 候选的双入口 Result 字段原生
  回归通过 1 项。Rustfmt、差异及文档结构检查通过。当前基点的正式双宿主 CI 待验。

# SPEC-0807：Conformance 离线回执绑定入口命令

> **性质**：验收合同与账本 · **状态**：done · **读取时机**：核对 V1/V2 归档的编译器与双入口 · **唯一真源**：本片归档命令证据与验证

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | 6 |
| 基点 | `ae329ae25ac2f08a2c4b82f64d23bd47a553fb88` |
| 路线图 | [V2](../../roadmap/by-stage.md#p5-验收与发布) |
| 前置 Spec | [SPEC-0567](../../specs/active/0567-v1-release-evidence.md) |

## 合同

Conformance 的运行器与离线核验复用同一 argv 构造。每条回执中的编译器参数须等于账本记录的
绝对 POSIX 路径，单文件须运行原探针文件名或程序的 `main.ko`，项目须运行 `project.toml` 的
`app.main`。核验根据记录重建命令，避免依赖验收宿主是否存在原编译器路径。

## 验收

- [PR #512 run 46348861809 attempt 1](https://github.com/Halckon/Koven/actions/runs/46348861809/attempts/1)
  的原始双宿主归档在新主干基点和修订后均通过离线完整检查，两次 stdout 逐字节一致，148/164 探针和
  2/10 程序的历史归档计数保持。
- 只把 Linux `e01_enum_when_bool_return` 的单文件 argv 替换成同一回执的项目 argv。基点退出 0，
  修订后退出 1、stdout 为空，stderr 精确定位单文件条目。
- macOS 的 Conformance Python 16 项通过，固定 Linux 镜像的同项定向回归通过。对照覆盖探针交换入口、
  程序换用其他编译器、编译器路径相对或含 NUL 四种变体。正式双宿主候选 CI 待验。

# SPEC-0597：`kovenc run` 转发失败时保留子进程退出状态

> **性质**：CLI 缺陷修复合同 · **状态**：in-progress · **读取时机**：维护 `kovenc run` 的子进程输出和退出状态时 · **唯一真源**：本次范围与验收记录

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 5 CLI 进程边界 |
| 迁移基点 | `736d80353503ffa6a0e1d02b987bc7ebd10d7d10` |
| 路线图 | [L21](../../roadmap/by-stage.md#p4-文本与-io) |
| 语言规范 | [Guide v0.47 程序、运行时与标准库](../../guide/13-program-runtime-standard-library.md#产物失败原子性与阶段边界) |
| 前置 Spec | [SPEC-0355](../../archive/specs/0355-abort-output.md) |

## 合同

单文件和项目 `kovenc run` 收集到已结束的子进程后，各自尝试写入和刷新 stdout、stderr。转发失败时仍以
已确定的状态退出，包括正常退出码与 `128 + 信号编号`。构建、启动、临时目录清理及信号状态恢复继续遵循
各自的错误处理规则。

## 验收

- 在主干 `736d8035` 的 macOS CLI 实跑两种入口，共 12 条命令。断开任一输出流会把真实子进程
  SIGABRT 的退出码 `134` 覆盖为 `2`，断开 stdout 还会丢失仍可接收的 abort stderr。
  正常子程序写入断开的 stdout 时也由 `0` 变为 `2`。完整双流时 abort 退出 `134`，
  构建诊断正常退出 `1`、stderr 断开时退出 `2`。所有用例均检查 CLI 私有运行目录回收。
- 在同一基点的 SPEC-0746 文本候选上只重链本片 CLI 三个源码改动，得到 macOS 二进制 SHA-256
  `6e55d6fce5fed7144841d45d8bd14cb20e1618f3468b2dbac1c51c527145c0d0`。同一探针的 12 条命令全部通过，
  两种入口分别保留断管后的 `134`、`0` 和另一流的完整字节。两条完整诊断与两条断 stderr 的诊断对照
  保留基点行为。组合运行回执 SHA-256 为
  `a8d1be93125a5a99324f68cbaf9f7dcf9e99e067e5fe07c123d193ea0ff23dd0`。
- 同一组合重新编译 `lang-cli`，在 macOS 定向运行 `native_cli` 的
  `run_preserves_child_status_and_surviving_stream_after_broken_pipe`，1 项通过。日志 SHA-256 为
  `fb0049c134474b4a4d8bfb5f6b8caac07c5d02dd66bff8bd994f072e96a248f4`。
- 初版基点 `fac039d0a2c704bb7c826bd9baa5fd0b50e54889` 复现断管红测。旧补丁从两入口通过
  `run_preserves_child_status_and_surviving_stream_after_broken_pipe`、81 项 CLI 单测及 2 项取消回归。
- 旧的 SPEC-0591 合验二进制在两入口用 `Err("program failure")` 验证断开 stdout 或 stderr 均退出 `1`，
  另一流字节保持。SPEC-0594 名义错误合验在两入口均取得断 stderr 后退出 `1`，stdout 精确为
  `before\nformatted\ndrop\n`。
- 在初版批跑中，`native_cli` 有 63 项通过、70 项触发直接执行构建产物的 10 秒超时，`project_cli` 有
  34 项通过、8 项触发同类超时。一条代表用例经初版基线复验同样超时。
- 正式双宿主 CI 待验。

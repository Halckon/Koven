# SPEC-0911：编译管线运行在固定大栈线程

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护 kovenc / lang-lsp 入口或递归阶段的栈预算 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4 |
| 语言规范 | 无语义变化 |
| 路线图 | V1 |
| 前置 Spec | 无 |

## 问题与根因

parser 递归预算（`MAX_RECURSION_DEPTH = 1024` 单位）内的最深合法嵌套会使 `kovenc` 以 SIGABRT 栈溢出崩溃，
而不是给出诊断：release 版在 `if` 嵌套 230–255 层、调用/`when`/块嵌套各自的预算上限处崩溃；debug 版约 95 层 `if`
即崩溃。lang-lsp 同样在主线程崩溃。

parser、名称、类型与 final admission 阶段各自在 32 MiB scoped 线程运行；所有权阶段没有，且其递归代价最高：

- debug（opt-level 0，无栈槽复用）：每层 `if` 约 88 KB，主要是 `check_expression_ast` 的 34 个分支各自保留
  `State`（464 B）与 `Result<Flows>`（480 B）临时槽（约 39 KB/帧），外加约 0.9 MB 固定底座帧。
- release：drop planner `owner_transport` 每层约 35 KB（`owner_if_expression` 约 15 KB/帧）。

所有权产物含 `Rc<()>` 身份见证（按指针比较、刻意线程局部），`Analysis` 不能跨线程返回，因此不在阶段内部开线程。

## 实现

- `kovenc` 与 `lang-lsp` 的 `main` 把整个管线放到名为 `kovenc` / `koven-lsp` 的线程，预留 256 MiB 栈（仅虚拟地址，
  页面按触及提交）；线程创建失败报错退出 2，worker panic 原样传播。
- 测试进程的 `RUST_MIN_STACK = 8 MiB`（`.cargo/config.toml`）保留：直接调用库函数的单元测试不经过上述入口。

## 非目标

缩小所有权/drop planner 的帧；为下游阶段引入独立深度预算；调整 parser 预算。

## 验收

- `lang-cli --test deep_nesting_cli`：`if` 255、调用 510、`when` 510、块 509 层（各自 parser 恰好接受的最大深度）
  `check` 成功；+1 层报 parser 预算诊断（退出 2）；`if` 255 层 `run` 输出正确。修复前 `check` 用例以栈溢出失败。
- `lang-lsp --test formatting_stdio`：打开 255 层 `if` 后服务存活并正常 shutdown；修复前主线程栈溢出。
- release `kovenc check` 在上述各边界深度成功。

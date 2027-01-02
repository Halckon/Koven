# SPEC-1601：子进程、终端尺寸与原始模式的合同补录与修正（SYS-PROC、SYS-TERM）

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `koven.system.Process` 与标准流终端接口的合同、审查结论与修正时 · **唯一真源**：本 Spec 的决策与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | 2–5 |
| 规范 | [Guide 13 子进程 `Process`](../../guide/13-program-runtime-standard-library.md#子进程-process)、[标准流信息与环境变量](../../guide/13-program-runtime-standard-library.md#标准流信息与环境变量)、[Guide 15 v0.110 启用边界](../../guide/15-conformance-and-staging.md#v0110-启用边界) |
| 批准依据 | 2027-01-02 main 经 #1052（`376239548`）并入 SYS-PROC 与 SYS-TERM 的实现而未更新 Guide；Feick 同日要求审查已实现部分，有用的或有问题的就修复并合入 |
| 依赖 | [SPEC-1600](1600-process-invocation-name-and-current-directory.md)（environment 源与按需加载）、[SPEC-1597](1597-io-s4a-error-reasons-and-awaitable-stdin.md)（`IoErrorReason`）、[SPEC-1594](1594-file-source-and-host-info.md)（标准流信息） |
| 影响范围 | `lang-codegen` 捕获管道、原始模式 runtime、`exitProcess` 与 abort 报告；`lang-std` environment 源的一条错误描述；Guide 02、13、15 |

## 背景

#1052 在 `koven.system` 加入 `Process.status`／`output`／`statusWith`／`outputWith` 与 `ExitStatus`、`ProcessOutput`，在 `koven.io` 加入 `TerminalSize`、三条标准流的 `terminalSize()` 与 `stdin.withRawMode`，
但 Guide 仍为 v0.109，其启用边界写明「子进程与终端模式不在本版」。本片在最新 main（`ea8f96a89`）上审查这两部分，补录规范，修正审查中实测到的缺陷；#1052 的公开签名、错误分类与返回形态不变。

## 审查结论

两份候选合同草案（2027-01-01 PROC-01、TERM-01，各 7 个待评审问题）的处理：

| 问题 | #1052 的回答 | 本片 |
|---|---|---|
| PROC 1 一次性还是流式 | 一次性 `status`／`output`，无流式句柄 | 采纳；向子进程写入标准输入列为缺口（见后续） |
| PROC 2 PATH 查找 | posix_spawnp：含 `/` 按路径，否则按当前进程 PATH | 采纳，写明不看 env 参数中的 PATH |
| PROC 3 状态表示 | `ExitStatus(code: Int?, signal: Int?)` | 采纳 |
| PROC 4 超时 | 无 | 维持不做 |
| PROC 5 SIGPIPE | 父进程不忽略 SIGPIPE，子进程继承默认处置（`yes \| true` 正常结束）；不写子进程 stdin，不涉及 EPIPE | 采纳 |
| PROC 6 启动前 flush | 标准输出无库缓冲，不隐式 flush | 采纳 |
| PROC 7 宿主 | Linux 与 macOS | 采纳 |
| TERM 1 挂载位置 | 挂在标准流上，与 `info`／`isTerminal` 同源 | 采纳 |
| TERM 2 带超时读 | 无 | 维持不做 |
| TERM 3 尺寸查询对象 | 三条流都有 `terminalSize()`，非终端或零尺寸为 null | 采纳 |
| TERM 4 信号时恢复 | 无 | 外部信号维持不做；`exitProcess` 与 abort 在本片修正为先恢复 |
| TERM 5 SIGWINCH | 无 | 维持不做 |
| TERM 6 多次进入 | 作用域形态，嵌套各自保存与写回 | 采纳（优于草案的报错方案，不会乱序恢复） |
| TERM 7 宿主差异 | 按宿主 `termios` 与 `cfmakeraw` | 采纳 |

资源与边界的实测（Linux x86_64）：300 轮成功、超限、找不到程序、带 cwd 与坏 cwd 调用后描述符数回到起点且无僵尸进程；超限时子进程被 SIGKILL 并回收；Koven 打开的 FileSource 不被子进程继承；子进程信号屏蔽与忽略集为空。

## 缺陷与修正

| # | 缺陷（实测） | 修正 |
|---|---|---|
| F1 | 捕获管道用 `pipe()` 建立，不带 close-on-exec：另一线程在捕获期间启动的子进程继承管道端，持有写端时捕获方等不到 EOF。三个线程循环运行 `sleep 1` 时，1500 次快速捕获中有 1 次等满约 1 秒 | 新内部 helper `koven.system.cloexec_pipe`：Linux `pipe2(O_CLOEXEC)`，macOS `pipe` 后立即 `fcntl(F_SETFD, FD_CLOEXEC)`；`dup2` 到子进程 1／2 的描述符不带该标志，照常继承 |
| F2 | `stdin.withRawMode` 的 block 内调用 `exitProcess` 或发生 abort 时，终端停留在原始模式（PTY 实测 `-icanon -echo`），abort 报告也以原始模式输出 | 最外层进入时把保存缓冲登记到 internal 全局 `koven.stream.raw_saved`，对应写回时清除；`koven.stream.raw_emergency_restore` 在全局非空时写回。`exitProcess` 在 `_exit` 前、abort 报告在写出前（线程模块在取得 abort 轮次后）调用 |
| F3 | 指定 cwd 而目录不存在时，错误描述为 `"program not found"`，宿主对二者报同一个 ENOENT | `statusWith`／`outputWith` 指定 cwd 时描述改为 `"program or working directory not found"`；kind 与 reason 不变 |

## 实现

- **runtime**：`process_pipes.rs` 新增 `define_cloexec_pipe`，`process_output.rs`、`process_spawn_output.rs` 改用它；`raw_mode.rs` 新增登记全局与 `define_stream_raw_emergency_restore`；
  `process_exit.rs` 在 `_exit` 前调用；`abort.rs` 的两个报告 helper 与无报告 abort 在有文件 runtime 时先调用（`RuntimeRequirements::terminal_restore` 给出 helper 名，文件 runtime 随后补函数体）。
- **标准源**：`environment.ko` 的启动失败描述按是否指定 cwd 区分。
- **规范**：Guide 13 新增「子进程 `Process`」，在标准流信息一节补入终端尺寸与原始模式；Guide 02 更新 `koven.system` 的按需加载名称；Guide 15 新增 v0.110 启用边界。

## 验收

`cargo test -p lang-cli --test native_cli sys_ io_terminal_size`（单文件与项目两种入口）：

| 场景 | 覆盖 | 位置 |
|---|---|---|
| 另一线程捕获期间（子进程 `sleep 1`）主线程启动的子进程列出自身 3 号以上描述符 | 为空（修正前列出对方的管道读端）；对方照常读到 4 字节 | `capture_pipes_are_not_inherited_by_a_concurrent_child_in_both_entries`（Linux） |
| PTY 上 block 内 `exitProcess(3)` 与 abort | 退出码 3／SIGABRT，`c_lflag`、`c_iflag`、`c_oflag` 与进入前一致，abort 报告完整 | `raw_mode_is_restored_when_the_block_exits_or_aborts_in_both_entries` |
| 指定不存在的 cwd | NotFound，描述 `program or working directory not found` | `process_with_cwd_and_env_runs_and_validates_in_both_entries` |
| #1052 既有 17 个 sys／终端测试 | 不变通过 | `sys_process`、`io_terminal_size`、`sys_invocation` |

真实程序（[Koven-Benchmarks](https://github.com/koven-lang/Koven-Benchmarks) `a2dd577`，release `kovenc`，本地改动未推送到该仓库）：

| 程序与驱动 | 结果 |
|---|---|
| GoAWK：无输入的管道命令改由 `Process.outputWith("/bin/sh", ["-c", cmd], …)` 执行，与仓库 `host_awk.py` 宿主转接（Python `subprocess` 运行同一 sh 命令）逐字节对照；覆盖 `system()` 返回值与输出顺序、`cmd \| getline` 与 `close` 状态、`yes \| true` 的 SIGPIPE、子 shell 退出码、`tr`、写文件 | 8/8 一致 |
| 同上，向命令写入数据的 `print \| "read x ; echo $x ; exit 12"` | 做不到：现行接口不能向子进程写标准输入（缺口，见后续）；`sort`、`cat` 仍走程序内模拟 |
| ripgrep `--pre`：去掉「需要宿主转接」的报错，按 `--pre-glob` 以 `Process.output(pre, [path], …)` 取预处理输出；与 ripgrep 16.0.0（`-j1`）对照 `cat`、大小写转换、按扩展名解压 gzip、带 `--pre-glob`、写 stderr 的预处理器、2 万行输出、二进制内容、`-l` | 8/8 一致（退出码、stdout、stderr） |

未覆盖：预处理器非零退出时 ripgrep 的错误文本未对照；macOS 只由 CI 覆盖；外部信号时的终端恢复不在本版。

## 后续（不在本片）

- **向子进程写入标准输入**：GoAWK 的 `print | cmd`、`read` 类命令需要；建议在 `outputWith` 旁增加带 `input: Array<UByte>?` 的形态，写入与两条输出的排空同在一个 poll 循环内。新增公开接口，待 Feick 裁定。
- **取走捕获的字节**：`ProcessOutput` 是普通 class，字段 `stdout`／`stderr` 不能移出、`Array` 也无 `clone`，调用者要逐字节复制才能得到独立的数组；可以给它加按 own 取走字段的方法，或改成可解构的形态（后者改变 #1052 的公开形态），待 Feick 裁定。
- 超时、流式句柄、外部信号时恢复终端、尺寸变化通知与带超时读取，按需要另立项。

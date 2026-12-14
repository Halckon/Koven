# SPEC-0969：koven.system.exitProcess

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护 `koven.system`、进程退出原语或 `kovenc test` 的 exited 判定时 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2（标准源授权）；4/5（进程退出原语）；CLI（测试监督） |
| 语言规范 | [Guide 13 进程退出](../../guide/13-program-runtime-standard-library.md#进程退出-kovensystemexitprocess) 与[测试进程与报告](../../guide/13-program-runtime-standard-library.md#测试进程与报告)（v0.86，[启用账本](../../archive/migrations/v0.86-enablement.md)） |
| 路线图 | L6（D9） |
| 前置 | 无 |

## 用户决定（2026-12-14）

D1 是（`koven.system`，显式 import）；D2 改写后是（不跑析构、不 join、不额外刷新，不等于 OS 不回收句柄）；D3 a（任意 Int，
只承诺 Linux/macOS 观察低 8 位）；D4 否（测试中 `exitProcess(0)` 不记 passed，非零退出不冒充 returned-error，记 `exited`）。
进程退出场景放子进程测试。

## 设计

1. **标准源**：新增 `crates/lang-std/koven/system/system.ko`（`package koven.system`），`fun exitProcess(status: Int): Nothing`
   调用宿主原语 `processExit(status)` 后接 `error(...)`，只为把结果类型接到 `Nothing`，运行时不可达。CLI 在
   `standard_sources.rs` 末尾追加该源（既有标准 descriptor 位置不变）并以 `authorize_system_source` 授权；只有这份实际
   SourceId 可调用 `processExit`，同键用户源与其他源调用报 L0164。
2. **原语**：`processExit` 复用宿主 IO 原语的调用管线，登记为 `FileOperation::ProcessExit`（符号追加在 `directoryLoad`
   之后，既有标准符号编号不变），签名 `(Int) -> Int`（名义 Int 结果从不产生），授权源单独为 system 源。Kani 枚举
   `verify_text_primitive_signatures_exhaustive` 扩到 33 个原语。SSA 为 `FileCall::ProcessExit { status }`，渲染为
   `file.process_exit`。
3. **宿主 helper** `koven.process.exit`（`llvm/runtime/file/process_exit.rs`）：若环境变量 `KOVEN_TEST_EXIT_MARKER` 存在，
   以 `O_WRONLY|O_CREAT|O_TRUNC|O_CLOEXEC`、权限 0600 创建该路径并关闭（失败忽略），然后 `_exit(status)`；之后
   `unreachable`。不运行析构、不 join、不刷新任何库缓冲（本库输出无库缓冲）。
4. **测试监督**：`kovenc test` 为每例在其私有临时目录（0700，随用例清理）放一个标记路径 `exited`，经上述环境变量交给
   子进程；完成后若标记存在即记 `exited`，判定先于退出码（timeout 仍最优先）。变量名由 `lang_codegen::TEST_EXIT_MARKER_VARIABLE`
   单一定义、CLI 引用。判定不读用户输出、不看退出码；JSON `version` 仍为 1，人类输出为 `FAILED (exited, …)`。
5. 离线所有权内核重放宿主（`scripts/loan_kernel/phase2_replay`）的标准源清单同步追加 system 源与授权。

## 验收（先写失败测试）

| 项 | 证据 | 结果 |
|---|---|---|
| 未 import 时 `exitProcess` 不可见；用户源码不能直接调用底层原语（L0164） | `native_cli process_exit::exit_process_requires_an_import_and_the_primitive_stays_private`（未 import 报 L0080，直接调 `processExit` 报 L0164）；`standard_sources::source_identity_tests` 同键用户源不获授权 | 通过 |
| `exitProcess(3)` 使 `kovenc run` 退出码为 3；`exitProcess(256 + 7)` 观察到 7；结果类型 `Nothing` 可用于分支 | `native_cli process_exit::exit_process_status_zero_and_plain_codes_pass_through_run`（0、3，含 Result 入口）与 `…skips_destructors_and_reports_the_low_eight_bits`（263→7，`if` 分支），单文件与项目入口 | macOS arm64 通过；Linux 依赖 CI |
| 不运行析构：带 deinit 打印的局部在 exitProcess 后不打印；之前已写出的 stdout 保留 | `…skips_destructors_and_reports_the_low_eight_bits`（stdout 恰为 `before local\n`） | macOS arm64 通过 |
| 子线程中调用结束整个进程，不 join 主线程持有的其他线程 | `…from_a_worker_ends_the_whole_process_without_joining`（另一线程阻塞在 receive，退出码 5、无输出） | macOS arm64 通过 |
| `kovenc test` 中 `exitProcess(0)` 与 `exitProcess(1)` 均记 `exited`（失败），JSON outcome 为 `exited`、exit_code 为实际码；正常返回仍 passed | `test_cli supervision::exit_process_is_exited_regardless_of_status`（JSON 与人类输出，returned-error 对照）；`run_control::test_output_tests::exit_marker_is_reported_independently_of_the_exit_status` | 通过 |
| 回归（macOS arm64，独立 target） | 实现前 4 个 native 用例红（L0148/L0080）；`cargo test -p lang-codegen --lib file` 51 项；`native_cli` 的 `process_exit` 4 项、`io_` 23 项、`thread` 13 项（`--test-threads=2`）；`test_cli` 14 项；`kovenc` 的 `standard_sources`/`run_control`/`unit_build::tests` 33 项；`lang-frontend` `type_checking` 116 项；重放宿主 `cargo test --offline`；`cargo fmt --check`；clippy（frontend、codegen、cli 全 target，`-D warnings`）；尺寸护栏；`check_docs` | 通过。Kani 本机未运行；Linux 依赖 CI；d10 夹具测试在本分支不存在，不适用 |

## 已知问题（与本片无关）

- `thread(move { exitProcess(5) })` 报 L0140：lambda 结果为 `Nothing` 时不提供推导依据（Guide 07），用例写作 `thread<Int>(...)`。
- 单文件 `kovenc run` 创建 `koven-run-<pid>-<n>` 临时目录时不重试，系统临时目录残留旧目录且 PID 复用时报 "File exists"。

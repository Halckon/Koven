# SPEC-1045：NET3 主机名解析超时

> **性质**：交付合同和验收账本 · **状态**：done · **读取时机**：维护 `SocketAddr.resolve` 的带时限重载、`connectHost` 带时限形态的解析段、`netResolveTimed` 原语与 `koven.net.resolve_timed`／`resolve_finish` runtime helper 时 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | `KOV-P5-NET3` |
| 所属 Phase | 2–5 |
| 语言规范 | 现行 [Guide 13 网络 owner 与 koven.net](../../guide/13-program-runtime-standard-library.md#网络-owner-与-kovennet)（v0.99 启用本 Spec 的重载与 `connectHost` 解析段的时限，见 [v0.99 启用账本](../../archive/migrations/v0.99-enablement.md)；v0.98 的十五个带时限重载见 [SPEC-1044](../../archive/specs/1044-net3-remaining-timeouts.md)）。候选稿为项目文件 `koven/proposals/2026-12-19-net3-resolve-timeout-draft.md`（基线 main `c073a0695`，Guide v0.98） |
| 批准依据 | 用户 2026-12-19「那现在可以继续做？」（继续做 resolve 超时）；2026-12-20 00:47 SGT「按建议来」：候选稿问题 1 取 A（每次带时限解析起后台线程跑 `getaddrinfo`，调用方等到截止时间）、问题 2 取 A（带时限 `connectHost` 的解析与连接共用整次调用的截止时间）、问题 3 取 A（到期后仍在跑的后台查询上限 64，超过时报 Other、不起线程）。用户 2026-12-20 08:38 SGT「启用并合入」：Guide 取下一个空号 v0.99 启用 |
| 前置 Spec | SPEC-1032、SPEC-1034、SPEC-1044 |
| 前置 ADR | 无 |
| 关联 ADR | [ADR-0026](../../adr/accepted/0026-linux-x86-64-native-host.md) |
| 阻塞项 | 无（Guide v0.99） |
| 影响范围 | `lang-frontend`、`lang-codegen`、`lang-std`、`lang-cli`（测试） |
| 语言语义变更 | 是（Guide v0.99）：新增 `SocketAddr.resolve(host, port, timeout)`；带时限 `connectHost` 的解析受时限约束。不新增 `NetErrorKind` case |
| 开发分支 | `feature/spec-1045-resolve-timeout`（基于 main `c073a0695`），经 PR #930 合入 main `358a87e98` |

前置 Spec 链接：[SPEC-1032](1032-net3-host-resolution.md)（`resolve`、`connectHost`、解析编码与状态码）、
[SPEC-1034](../../archive/specs/1034-net3-timeouts-runtime.md)（截止时间与等待循环、`TimedOut`）、[SPEC-1044](../../archive/specs/1044-net3-remaining-timeouts.md)
（带时限 `connectHost` 的按地址平分）。

## 1. Goal

完成后（Guide v0.99 启用）：

- `SocketAddr.resolve(host: String, port: UShort, timeout: koven.time.Duration): Result<Array<SocketAddr>, NetError>`
  （companion）在时限内返回与无时限 `resolve` 逐字节相同的结果，到期返回 `TimedOut`「timed out」（`operation`
  `SocketAddr.resolve`，`endpoint` 为空）；
- `TcpStream.connectHost(host, port, timeout)` 的解析也受整次调用的截止时间约束：解析到期即 `TimedOut`（`endpoint` 为空），
  之后的按地址平分不变。

## 2. 背景

`getaddrinfo` 是同步接口，没有可移植的取消方式。SPEC-1044 的带时限 `connectHost` 只能在解析结束后发现已过期，
`SocketAddr.resolve` 则完全没有时限。用户 2026-12-19 要求补上，并选了后台线程方案。

## 3. 范围与需求

### 3.1 标准源

- 规则顺序：主机名规则（`netHostRejection`）→ `InvalidInput`；非正时长 → `TimedOut`，不解析、不起线程；之后
  `netResolveAllTimed(host, port, deadline, operation)`。
- 状态 -11 → `TimedOut`「timed out」；新状态 -17 → `Other`「too many pending host lookups」；其余同 `netResolveError`。
- 带时限 `connectHost` 改用 `netResolveAllTimed`，与连接尝试共用一个截止时间。

### 3.2 原语与 runtime

- 隐藏原语 `netResolveTimed(host: String, raw: inout Array<UByte>, deadline: Long): Long`：借用同 `netResolve`（String
  共享、地址数组独占），授权只认 net 标准源；Kani 标签 61（追加）。
- `koven.net.resolve_timed`：输入检查同 `resolve`（共用代码）并先于时钟；截止时间已过即 -11，不起线程、不调用
  `getaddrinfo`；上限检查；之后 `malloc` 一个共享块（引用计数 2、状态、EAI 码、`addrinfo*`、一对 `FD_CLOEXEC` 管道、
  主机名副本），`pthread_create` 后 `pthread_detach`。
- 工作线程：`getaddrinfo`（提示同 `resolve`），写入结果后原子地把状态换成 DONE；原状态为 RUNNING 时向管道写一个字节，
  为 ABANDONED 时自行 `freeaddrinfo` 并把放弃计数减一；然后放下自己的引用。
- 调用方：以 SPEC-1034 的等待循环在管道读端等到截止时间（EINTR、`poll` 超时、虚假就绪都不重置）。完成时经
  `koven.net.resolve_finish` 编码结果（无时限 `resolve` 也改用它，恰好一次 `freeaddrinfo`）；到期或等待失败时尝试把
  RUNNING 换成 ABANDONED：成功则放弃计数加一、返回 -11（等待失败返回按 errno 分类的状态），地址数组不变；失败说明
  工作线程刚好完成，照常取结果。谁放下最后一个引用谁关闭管道两端并释放共享块。
- 上限：进程级计数 `koven.net.resolve_pending`，起线程前读取，达到 64 即返回 -17（软上限：并发调用者可能短暂超出几个）。
  `malloc` 失败为 Other；`pipe` 失败释放后按 errno 返回；`pthread_create` 失败关闭管道、释放后返回 Other。
- `thread.rs` 的 `ThreadPrimitives::declare` 复用已有的 `pthread_create`／`pthread_join` 声明，同一程序同时用线程与
  带时限解析时只有一个符号。

## 4. 非目标

取消正在进行的 `getaddrinfo`（到期后它仍在后台跑到系统解析器自行放弃）；自建 DNS 客户端；Happy Eyeballs；Windows。

## 5. 验收标准

- [x] 运行时注入（`resolve_timed_driver.c` + `resolve_timed_tests.rs`，可控的 `getaddrinfo` 垫片）：结果与 `resolve` 逐字节
      相同（数组长 19、38、1216；成功、NONAME、空列表）；截止时间已过不起线程、不解析，输入错误先于时钟；到期不早于
      时限、不等查询、数组不变，放行后工作线程释放列表与共享块（`freeaddrinfo` 计数、描述符回到基线）；时限内完成同
      无时限结果；上限 64 后返回 -17、不解析不起线程，工作线程结束后恢复；`pthread_create` 失败无泄漏；进程退出时仍有
      阻塞的工作线程。Linux 上除注入 spawn 失败外均另在 ASan＋LSan 下复跑。
- [x] 端到端两入口程序 `timeout_resolve`（时限内结果逐元素等于无时限 `resolve`；零与负时长 `TimedOut`；空主机名、方括号
      主机名在非正时长下仍为 `InvalidInput`；带时限 `connectHost` 照常连上）。
- [x] 解析到期的端到端（`net_resolve_timeout_faults.rs`，Linux，`LD_PRELOAD` 让 `getaddrinfo` 变慢，两入口）：1500 ms 的查询、
      200 ms 时限时 `resolve` 与 `connectHost` 都在不早于 200 ms、远早于查询结束时 `TimedOut`，`endpoint` 为空、没有连接；永不
      应答的查询同样到期且进程正常退出；100 ms 的查询、3 s 时限时解析成功并连上。
- [x] `conformance::net_timed` 非正时长计数迹线含 `getaddrinfo=0 thread=0`。
- [x] Linux ASan／LSan：timeout 程序集 10 程序 × 两入口 20／20 干净。
- [x] macOS：`net_timeout`、`net_timeout_leaks`（10 程序 0 泄漏）与运行时注入（3 个 `resolve_timed` 测试）：CI 通过（§10）。
- [x] Kani `verify_text_primitive_signatures_exhaustive`（标签 61）：CI 通过（§10）。
- [x] Guide 13／15 启用：Guide v0.99（启用时 main `c073a0695` 为 v0.98，取下一个空号），冻结 v0.98 快照并登记
      [v0.99 启用账本](../../archive/migrations/v0.99-enablement.md)（§10「启用」）。

## 6. 技术方案与边界

- frontend：`register_net_names` 追加 `netResolveTimed`；`StandardPrimitiveKind::NetResolveTimed`。
- codegen：`NetCall::ResolveTimed { host, raw, deadline }`；runtime 新文件 `net/resolve_timed.rs`；`resolve.rs` 拆出
  `resolve_rejected`（输入检查）与 `resolve_finish`（EAI 映射、遍历去重编码、恰好一次 `freeaddrinfo`）。
- 标准源：`netTimedResolve`、`netResolveAllTimed`；`netTimedConnectHost` 改用后者。
- 选管道而非条件变量：macOS 没有 `pthread_condattr_setclock`，条件变量不能按单调时钟截止；管道复用现有等待循环。
  每个在途查询占两个描述符，被放弃的查询在工作线程结束前一直占着，上限时至多 128 个。

## 7. 实施计划

1. [x] 原语、SSA、runtime、注入测试 → `runtime::net`、`resolve_timed_tests`
2. [x] 标准源重载、`connectHost` 解析段、端到端与解析到期测试 → `native_cli net_`
3. [x] 两宿主证据（macOS、Kani）→ CI 通过
4. [x] Guide 启用 → Guide v0.99，`python3 scripts/check_docs.py`

## 8. 提交计划

| 顺序 | 提交边界 | 提交 |
|---|---|---|
| 1 | 原语与 runtime | `e92768c06` |
| 2 | 标准源重载、connectHost 与测试 | `b7042ad42` |
| 3 | Spec 与架构文档 | `975e85c9a`、`164834f39` |
| 4 | Guide v0.99 启用 | 本提交 |

## 9. 未决问题与已知边界

- 到期后那次 `getaddrinfo` 仍在后台运行，直到系统解析器自行放弃（通常数秒）；期间占一个线程、两个描述符与少量内存。
- 上限是软上限：计数在起线程前读取而不预占，并发调用者可能短暂超出几个。
- 工作线程恰好在截止时刻完成时，调用方取到真实结果而不是 `TimedOut`；结果编码期间越过截止时间也照常返回成功。
- 解析到期的端到端只在 Linux 用 `LD_PRELOAD` 验证；macOS 依靠运行时注入（同一代码路径）。

## 10. 验证记录

本机 Linux x86_64，分支 `feature/spec-1045-resolve-timeout`（`b7042ad42`）。

| 验收项 / 命令 | 结果 | 说明 |
|---|---|---|
| `cargo test --locked -p lang-cli --test native_cli net_ --no-fail-fast` | 98 passed，9 failed，1 ignored；9 例为本机无 IPv6 的既有 `environment blocked:` | 含 `net_timeout`、`net_resolve_timeout_faults` |
| `cargo test --locked -p lang-codegen --lib net`；`--features loan-observation-test-support --lib llvm::runtime::net` | 38 passed；13 passed | 含 4 个 `resolve_timed` 测试 |
| `cargo test --locked -p lang-codegen --lib llvm::`、`--lib thread`；`native_cli thread` | 104、6、13 passed | `pthread_create` 声明复用 |
| `cargo test --locked -p lang-frontend --test net_frontend_types`、`--lib type_checking` | 19 passed；118 passed，1 ignored | — |
| `phase2_replay`、`loan_kernel/rust`（`--offline`） | 567、124 passed，0 failed | — |
| Linux ASan／LSan（timeout 程序集导出后按 `check_clean_llvm` 手动编译运行） | 20／20：10 程序 × 单文件／项目，均干净 | — |
| `cargo fmt --all -- --check`、`cargo clippy --locked -p lang-frontend -p lang-codegen -p lang-cli --all-targets -- -D warnings`、`check_docs.py`、`check_rust_sizes.py --base origin/main` | 通过 | — |
| 完整 CI（workflow_dispatch run 50520228725，头 `975e85c9a`） | 19 作业成功、1 个按条件跳过。macOS Targeted Tests：`net_timeout` 13 例（含 `timeout_resolve`）、`net_timeout_leaks`（10 程序 × 两入口 0 泄漏）、`resolve_timed` 3 个运行时测试通过；pf 步骤打印 `stalled connect via KOVEN_STALLED_CONNECT_PORT=47391` | — |
| Kani（Parser Formal F6 run 50520230510）、Kernel Prototype（run 50520232415） | 均成功 | — |

### 启用（2026-12-20，Guide v0.99，基于 main `c073a0695`）

本机同上。只改文档：Guide 13 网络表（新增带时限 `resolve` 一行）、开头「不隐式创建线程」一句、解析段与「超时」两段
（十六个重载，带时限解析的后台查询、到期、上限与 `connectHost` 解析共用截止时间）；Guide 15 新增 v0.99 启用边界；冻结
v0.98 快照（十六页仅机械调整外部相对链接，反向还原逐页一致）；SPEC-1044 §4、§9 指向本 Spec 的补齐说明。

| 验收项 / 命令（目标与过滤器） | 结果（实际测试数） | 未运行原因 / 复用证据 |
|---|---|---|
| `python3 scripts/check_docs.py`、`python3 scripts/gen_spec_dag.py` | 通过；DAG 无变化 | Guide 13 为 799 行（入口上限 800） |
| `python3 scripts/check_api_examples.py --cli target/debug/kovenc`、`python3 scripts/check_tutorial.py` | 通过；43 例执行 | — |
| `cargo test --locked -p lang-frontend --test guide_litmus` | 23 passed | — |
| `python3 -m pytest scripts/tests -k 'not u0'` | 1273 passed，1 skipped，32 deselected | — |
| v0.98 快照反向还原（`](../../../` → `](../`）与 main `c073a0695` 的 `docs/guide/` 逐页比较 | 16／16 一致 | — |
| 实现、运行时与两宿主证据 | 未重跑 | 本次不改代码，复用上表与完整 CI（run 50520228725） |

### 合入（2026-12-20，PR #930）

| 验收项 / 命令（目标与过滤器） | 结果（实际测试数） | 未运行原因 / 复用证据 |
|---|---|---|
| PR #930 最终头 `81b81476a` 的完整 CI | `CI Passed` 成功；macOS `native_cli net_*` 87 passed（`net_timeout` 12、`net_timeout_leaks`、`resolve_timed` 运行时 3 例、pf 步骤），Linux 107 passed（含 `net_resolve_timeout_faults` 3）；`Scoped IPv6 Link-Local` 成功 | run 50562388973（job 156016486124／156016486134／156016486122），2026-12-20；PR 合入 main `358a87e98`（Guide v0.99） |
| main `358a87e98` `F6 Kani (lang-frontend rest: 178 harnesses)` | `verify_text_primitive_signatures_exhaustive`（`tag < 62`，含标签 61）VERIFICATION SUCCESSFUL；178／178 | run 50568292149，job 156034062766，2026-12-20 |

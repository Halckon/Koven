# SPEC-0927：NET0 socket owner、release token 与平台适配层

> **性质**：交付合同和验收账本 · **状态**：done · **读取时机**：维护 `koven.net`、`NetHandle`、socket 原语或平台适配层时 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | `KOV-P5-NET0` |
| 所属 Phase | 2–5 |
| 语言规范 | [Guide 13 网络 owner 与 koven.net](../../guide/13-program-runtime-standard-library.md#网络-owner-与-kovennet)（v0.79） |
| 批准依据 | 用户 2026-12-11 确认（[v0.79 启用账本](../../archive/migrations/v0.79-enablement.md)），含 IO2 前置依赖裁剪例外 |
| 前置 Spec | 无 |
| 前置 ADR | 无 |
| 关联 ADR | [ADR-0045](../../adr/accepted/0045-thread-entry-contract.md)（内建资源类型与平台策略的先例） |
| 阻塞项 | 无（Guide v0.79 起启用，NET1–NET3 与超时在 v0.99 前启用）。§5 最后 5 项已于 2026-12-20 补测补记（§10「收尾补测（2026-12-20）」） |
| 影响范围 | `lang-frontend`、`lang-codegen`、`lang-codegen-kernel`、`lang-cli`、`lang-std` |
| 语言语义变更 | 是（Guide v0.79） |

## 1. Goal

完成后，`import koven.net.*` 的程序可以在 Linux x86_64 与 macOS arm64 上 `TcpListener.bind` 一个数字
loopback 地址、读取 `localAddr()`、显式 `close()` 或在作用域结束时自动关闭；关闭恰好发生一次，
close 的 Result 反映宿主实际关闭结果；旧 owner 的清理不会关掉复用了同一描述符数字的新 owner。

## 2. 背景

NET0 实测（项目文件 `koven/reviews/2026-12-11-net0-resource-contract.md`）证明普通 Unit/Refine 路径已能
表达消费式 close、作用域清理、`?`、`main -> Result`；但源码层 `class + deinit` 模拟的释放发生在
close 的 Result 形成之后，拿不到真实关闭错误。收敛稿首选「与 Thread 同源、不可伪造、由受信任
runtime 入口一次性接管的 release token」。条件 close 等缺口属于 E2/E3，另有交接清单，不在本片。

## 3. 范围与需求

- **release token**：编译器内建、不导出的 MoveOnly 资源类型 `NetHandle`（与 `Thread`、`Sender` 同一
  身份机制），只在授权标准源 `koven/net/net.ko` 内可解析；没有构造器。物理表示为描述符整数，
  不进入用户可见类型。drop glue 调用适配层 close 并丢弃结果。
- **受信任入口**（隐藏原语，只在授权源内可解析，后端凭调用描述符识别，不按名称猜）：
  - `netTcpOpen(high: Long, low: Long, familyPort: Int): Long`：socket + 选项 + bind + listen；
    地址按两个 64 位字装入（IPv4 只用 `low` 的低 32 位），`familyPort = family << 16 | port`（family 为 4 或 6）。成功返回描述符（≥ 0），任一步失败时在入口内部
    关闭描述符并返回负状态码。
  - `netAdopt(fd: Long): NetHandle`：把 `netTcpOpen` 刚返回的非负描述符收为 token；之后由 token 唯一负责释放。
  - `netLocalAddr(h: NetHandle, inout raw: Array<UByte>): Int`：共享借用 token、独占借用调用方的地址数组，
    一次 getsockname 读出完整本端地址；返回 0 或负状态码（IPv6 非零 scope id 返回 Unsupported），状态与地址
    数据分开交回。成功时 `raw[0]` 为 4 或 6，`raw[1..3)` 为网络序端口，其后为网络序地址（IPv4 4 字节、IPv6
    16 字节）；数组短于 19 字节时不做系统调用、不写数组并返回 InvalidInput。入口不保留任一借用。
  - `netClose(own h: NetHandle): Int`：消费 token，恰好一次调用宿主 close；不对 EINTR 重试。
  - 形状取舍：原语只收发标量、token 与 `netLocalAddr` 的独占地址数组，不在后端构造 `Result`；源码不逐元素
    写 `inout` 数组（E2/E3 缺口 C2），地址字节由受信任入口一次写入。失败分支没有活 token，因而不依赖条件
    close。描述符只以整数存在于授权源的 `netTcpOpen`→`netAdopt` 之间，之后关闭权与读取都经 token；用户源
    无法触达。
  - 借用边界（C8）：`TcpListener.localAddr()` 只把 `this.handle` 共享借给授权源私有函数
    `netReadLocalAddr(handle: NetHandle)`，后者再把同一借用与局部数组交给 `netLocalAddr`。子借用在调用结束时
    归还，父 owner 之后可再借、显式 close；借来的 token 不能被消费、返回、装进新 owner（L0133），非 own
    方法不能取走字段（L0132）。Refine 准入只为 `NetHandle` 的 Borrow 形参新增一类，用户源无法命名该类型。
  - `NetHandle` 不可比较、不可跨线程传递（与 `Thread` 相同，NET0 不需要）、不可构造。
- **公开表面**（`koven/net/net.ko`，Koven 源码）：`IpAddr`、`SocketAddr`、`NetErrorKind`、`NetError`、
  `TcpListener`。`TcpListener` 是只持有私有 `NetHandle` 字段的 value class；`own fun close()`
  解构 `this` 后把 token 交给 `netClose`，再把状态码映射为 `NetError`。用户无法命名 `NetHandle`，
  私有字段不可解构，因此无法伪造或取出 token。
- **平台适配层**：`lang-codegen/src/llvm/runtime/net.rs`（含 Linux/macOS 的 sockaddr 布局、errno 访问与
  errno → 状态码映射）。按 Z3，socket 相关的系统接口只在该模块声明；每个入口写平台无关的合同注释。
- **布局前置**：`NetError.endpoint: SocketAddr?` 需要非泛型 ordinary class 中可空的非泛型 value class
  字段。`unit_plan/runtime_layout.rs` 的顶层 nullable 字段门禁在原有 String、direct owner parameter、
  非泛型 class 之外放行非泛型 value class；可空 enum class 字段仍保持门禁（读取会落到 Compatibility）。
- **标准源写法约束**：`net.ko` 只用今天能走 Refine 的形状（无条件 close、无带活 owner 的 `if` 内
  提前 return、不读 `r.error.field`；借用接收者的 String 字段用拼接而非插值读出；不插值、也不在借用接收者上
  显式调用用户 Display 值的 `toString`，地址文本由私有函数拼出）。标准源位于每个 unit：Display 重细化的插值会让
  unit 内任何条件资源证明（prepared partial resource）失效，曾使 12 个既有条件资源 CLI 用例失败。验收时逐函数确认
  路由不是 Compatibility。

## 4. 非目标

TCP 连接、accept、读写、半关闭、超时（NET1）；UDP（NET2）；DNS 与 IPv6 scope；把 fd 暴露给用户；
用户 FFI；条件 close、inout 数组形参写元素、提前 return 与载荷字段读取（E2/E3）；Windows。

## 5. 验收标准

- [x] `native_cli net_listener` 单文件与项目入口一致：bind `127.0.0.1:0` 与 `[::1]:0`、`localAddr` 端口非 0；
      显式 close 返回 Ok；作用域结束自动关闭；关一个留一个；`?` 传播 bind 错误且未发布描述符被关闭。
      2026-12-20 复核：除「`?` 传播 bind 错误」外均有两宿主 CI 证据（§10「CI 证据回填」）——`bind_loopback_and_close_at_scope_end_on_both_entries`、
      `local_addr_twice_before_consuming_close_on_both_entries`（显式 close 为 Ok）、`net_stream_ipv6::koven_listener_and_stream_exchange_bytes_over_ipv6_loopback_on_both_entries`
      （`[::1]:0` 两入口）、`net_stream::accept_in_a_loop_with_explicit_close_on_both_entries` 与 `connect_accept_and_close_each_owner_on_both_entries`
      （关一个留一个）。main 上没有让 `TcpListener.bind(...)?` 失败并传播的程序（未发布描述符的关闭只由不经 `?` 的
      `bind_to_a_port_in_use_reports_address_in_use_without_leaking` 覆盖），故不勾。
      2026-12-20 补测：`net_listener::bind_failure_propagates_through_question_mark_without_leaking_on_both_entries`
      让 `TcpListener.bind(addr)?` 的 `AddressInUse` 经 `?` 传到调用方（kind、operation、endpoint、描述），两入口在
      `RLIMIT_NOFILE = 32` 下各 100 轮全部传播且不触 EMFILE，证明未发布的描述符被关闭；两宿主 CI 通过（§10）。
- [x] 真实 fd 观察：测试驱动在子进程中统计打开描述符，close 后与作用域结束后计数回到基线。
      以逐代 strace 核对代替计数（Linux）：[#896 Linux fd 严格验收](../../reviews/2026-12-18-pr896-linux-fd-acceptance.md)在 main
      `d01aad7a5` 上对 NET1 固定语料 26 个程序 × 单文件／项目入口（含监听器 100 轮的 d0）逐个 socket／accept 描述符代际核对，
      962 个代际各恰好一次 `close() = 0`，无泄漏、无重复关闭、无失败的 close，52/52 通过；两宿主另有 `RLIMIT_NOFILE = 32` 下作用域
      结束 200 轮、显式 close 后重绑 64 轮不触 EMFILE 的 CI 证据。macOS 没有逐代轨迹（见 sanitizer／`leaks` 一项）。
- [x] fd 复用对照：关闭 owner A 后新建 owner B 复用同一数字，A 的外壳清理不关闭 B（B 之后仍可 `localAddr`）。
      `net_listener::local_addr_borrow_ends_and_the_listener_stays_usable`：`l.close()?` 后在同一地址 `TcpListener.bind` 得到
      新 owner（两次之间不打开其他描述符，按 POSIX 取最小可用号即 A 的号；§10 strace 亦见 close 后 `socket` 复用 fd 3），
      `again.localAddr()? == addr`，`RLIMIT_NOFILE = 32` 下 64 轮全部成功；main `8b2ae43a5` 与 PR #930 头的 Linux／macOS CI 通过。
- [x] 错误路径：重复 bind 同一端口得到 `AddressInUse`；IPv6 在宿主不可用时记录为环境阻塞，不算通过。
      `bind_to_a_port_in_use_reports_address_in_use_without_leaking`（100 轮 `AddressInUse`、低描述符上限不泄漏）两宿主 CI 通过；
      CI 两宿主有 IPv6 回环（`net_ipv6_preflight` 通过），`ipv6_loopback_binds_or_reports_unsupported` 走真实 `[::1]` 分支通过。
- [x] compile-fail：close 后再用（L0131）、活动借用期间 close（L0135）、用户源码命名 `NetHandle` 或调用
      `netClose`（L0080）、构造 `TcpListener(...)` 或按名解构其私有字段（可见性诊断）。
      2026-12-20 复核：除 L0135 外由 `net_listener::user_source_cannot_reach_the_token` 覆盖并在两宿主 CI 通过；main 上没有
      `TcpListener` 在活动借用期间 close 的 L0135 用例（`net_frontend_types` 的 L0135 是 NET2 两数组同一），故不勾。
      2026-12-20 补测：`net_listener::close_during_an_active_borrow_is_rejected_on_both_entries` 覆盖三种活动借用
      （借用返回值之后仍用、同一调用里先借用的实参、捕获 listener 的 lambda 之后仍调用），两入口都报 L0135 并标出
      冲突借用的起点；借用在 close 前结束的对照两入口通过检查。两宿主 CI 通过（§10）。
- [x] `lang-codegen` verifier 单测：`NetHandle` 操作的所有权效果；drop glue 内核门新增分类，Kani 枚举同步。
- [x] `net.ko` 全部函数路由为 Refine（插桩或 codegen 单测证明）。以本地插桩证明（§10「本片程序与 `net.ko` 逐函数路由」与
      C8「验收程序逐函数路由 23 个函数全部 Refine」两行）；插桩不入仓，没有常驻单测。
      这一证据只覆盖当时（NET0 与 C8）的 `net.ko`；之后 NET1–NET3 与超时新增的函数不在其内（§11 亦注明）。
- [x] Linux：ASan/LSan 下上述程序无报告；macOS arm64：`leaks --atExit` 0 泄漏。两宿主结论分开记录。
      2026-12-20 复核：Linux 已有本地 ASan／LSan 记录（§10），CI 只运行导出 `net_listener_program_exports_verified_sanitizer_ir`；
      macOS 上 NET0 这组程序没有 `leaks` 检查（NET1 的 `net_stream_leaks` 程序集含 bind／localAddr／close，但不是本项程序），故不勾。
      2026-12-20 补测：NET0 程序集（`lang-codegen/tests/fixtures/net_listener_programs.rs` 4 个程序：bind／两次 localAddr／
      显式 close 与作用域结束 100 轮、bind 失败经 `?` 100 轮、close 后重绑 64 轮、条件关闭与词法 drop 交替）由两宿主共用。
      Linux：`native_sanitizer_tests::conformance::net_listener` 导出 8 份 IR（4 程序 × 2 入口），本机在 `90d38687b` 按
      `check_clean_llvm` 的方式编译运行 ASan 与 LSan，8/8 退出 0、stdout 与 expected 逐字节一致、stderr 为空；CI 只跑导出。
      macOS：`net_listener_leaks::net_listener_programs_report_zero_leaks_under_macos_leaks_on_both_entries` 在 CI
      `macos-15` 通过（`leaks --atExit` 0 泄漏）。两宿主结论分开记录在 §10。
- [x] close/EINTR：Linux glibc 与 macOS 各自记录宿主行为（故障注入与宿主实测分开），不混用结论。
      2026-12-20 复核：Linux 两项已记录（§10）；macOS 仍未执行。
      2026-12-20 补测：`llvm::runtime::net::close_host_tests::close_interrupted_while_lingering_is_recorded_and_releases_the_descriptor`
      在两宿主 CI 上让真实 close 因 SO_LINGER 阻塞、200 ms 后被无 SA_RESTART 的 SIGALRM 打断，直接调宿主 close 与调
      runtime helper 各记一次，不做插桩。Linux：close 返回 0、errno 0，描述符已关（EBADF）。macOS：close 返回 -1、
      EINTR，描述符同样已关；runtime helper 返回 -6（公开为 Other）且不重试。两宿主都在中断时释放描述符，与
      `netClose` 不重试的假设一致（§10）。
- [x] Architecture（`ssa-codegen-runtime.md`）与 Guide 覆盖账本同步。（Architecture 已同步；Guide 覆盖账本待 NET0 收口）
      2026-12-20 复核：Architecture 已随 NET0–NET3 与超时同步；Guide 覆盖账本（`architecture/guide-conformance.md`）仍无 `koven.net` 条目。
      2026-12-20 补记：[Guide 覆盖账本](../../architecture/guide-conformance.md#网络-owner-与-kovennet)新增 koven.net 一节，按范围列出 native 证据与各 Spec。

## 6. 技术方案与边界

- frontend：`register_net_names`（仿 `register_concurrent_names`）登记 `NetHandle` 与原语，授权绑定
  `koven/net/net.ko` 的实际 `SourceId`；`NetHandle` 归类为资源。
- codegen：SSA 新增 `NetHandle` 类型（MoveOnly、first-class）与单一 `Operation::Net`（四种形态）；refine 在
  标量原语 build 与 heap subset 中接入；兼容路径不接。
- runtime：`net.rs` 生成 `koven.net.*` 内部 helper，调用宿主 `socket/setsockopt/bind/listen/getsockname/close`。
- std：`koven/net/net.ko` 登记到 `lang-std` 与标准源身份表。

## 7. 实施计划

1. [x] 前端名称与类型：`NetHandle`、原语、授权源 → 验证：前端单测与 `standard_environments` 快照
2. [x] `net.ko` 值类型（IpAddr、SocketAddr、NetErrorKind、NetError）与 Display，及可空 value class 字段布局 → 验证：`native_cli net_values` 单文件/项目
3. [x] SSA 类型、操作、verifier、drop glue 内核门 → 验证：codegen 定向单测与 Kani 枚举
4. [x] runtime 适配层（Linux 实测；macOS 由 CI `macos-15` 运行通过） → 验证：`native_cli net_listener`
5. [x] 真实 fd、复用对照、sanitizer → 验证：§5 对应条目
6. [x] 同步 Spec 验收记录与 Architecture → 验证：`check_docs.py`

## 8. 提交计划

| 顺序 | 提交边界 | 建议提交信息 |
|---|---|---|
| 1 | 前端名称、类型与授权源 | `feat(frontend): koven.net 内建 NetHandle 与授权原语 (SPEC-0927)` |
| 2 | 标准源值类型 | `feat(std): koven.net 地址与错误类型 (SPEC-0927)` |
| 3 | SSA、verifier、runtime 适配层与 native 测试 | `feat(codegen): NetHandle 与 socket 平台适配层 (SPEC-0927)` |

## 9. 未决问题

- 候选条文 §6 三项已按推荐裁定：`IpAddr` 为带 payload 的 enum class；首版无文本解析；backlog 不公开（固定 `SOMAXCONN`）。
- ~~`netTcpListen` 的返回形状~~ 已裁定（2026-12-12）：改为 `netTcpOpen` 返回描述符或负状态码、`netAdopt`
  收为 token（§3）。实测 Refine 不准入 `Result` 携带 MoveOnly 载荷的 `?`/`.value`（交接清单 C7），且后端
  构造 `Result` 与 `inout` 数组写元素都会引入额外缺口；选择不改变公开表面。
- ~~`localAddr` 借用 token~~ 已裁定并落地：用户 2026-12-12 选 2，先用私有只读描述符副本过渡；C8（SPEC-0932）
  合入后，用户 2026-12-13 决定 Socket 线改为借用 `NetHandle` 的受信任入口并去掉副本，`localAddr()` 一次读取
  完整地址、状态与数据分开返回，放开准入前验证子借用结束、父借用仍有效、不能转成 own（§3）。

## 10. 验证记录

| 验收项 / 命令（目标与过滤器） | 结果（实际测试数） | 未运行原因 / 复用证据 |
|---|---|---|
| `cargo test -p lang-frontend`（含 `net_frontend_types` 5 项、`standard_environments` 快照、原语签名内核单测） | 4533 passed（276 个测试目标） | main 1ad8756c5 上 |
| `cargo test -p lang-lsp` | 291 passed | 补 `NetHandle` 无成员分支 |
| `cargo check --workspace --tests`；`phase2_replay` `cargo check --tests` | 通过 | — |
| `borrow_result_kernel_kani` 原语签名证明扩到 30 个原语 | 未运行 | 本机无 Kani，交 CI |
| `cargo test -p lang-cli --test native_cli net_values` | 3 passed | —
| `cargo test -p lang-cli --bins standard_sources`／`unit_build::tests` | 16／2 passed | — |
| `cargo test -p lang-std`；`scripts/loan_kernel/phase2_replay` `--test general_standard` | 1／3 passed | — |
| net_values 三个程序逐函数路由 | 全部 Refine | 本地插桩（不提交）观察 |
| `cargo test -p lang-codegen`（含 `net_operation_tests` 3 项：类型合同 5 种破坏、close 消费 token、渲染确定） | lib 4109 passed，其余目标全过 | — |
| `cargo test -p lang-codegen-kernel` | 51 passed | drop glue 门 `NetHandle → NoOp`；Kani 枚举 `% 21` 未运行（本机无 Kani） |
| `cargo test -p lang-cli --test native_cli net_`（`net_values` 3、`net_listener` 6） | 9 passed | Linux x86_64 |
| ├ bind `127.0.0.1:0` 与作用域结束关闭（单文件/项目入口） | 通过 | strace 见 socket(SOCK_CLOEXEC)、SO_REUSEADDR、bind、listen(4096)、作用域结束 close |
| ├ `RLIMIT_NOFILE=32` 下 200 次 bind+drop 全成功 | 通过 | 证明 drop 释放描述符 |
| ├ 同端口重复 bind 100 次均为 `AddressInUse`，且同一 rlimit 下不泄漏 | 通过 | 证明失败路径内部关闭 |
| ├ `localAddr` 返回内核分配端口；固定端口回读一致 | 通过 | getsockname |
| ├ `[::1]:0` | 环境阻塞 | 本机无 IPv6（EAFNOSUPPORT）；测试改为断言 `Unsupported` 分类 |
| └ 用户源编译失败：命名 `NetHandle`/原语（L0080）、伪造 owner（L0084）、解构（L0080）、读描述符副本（L0080 private）、close 后再用（L0131） | 通过 | 活动借用期间 close（L0135）未写 |
| `cargo test -p lang-cli`（全部目标） | 除 1 项外全过 | `project::tests::unreadable_directory_and_source_report_io_operations` 以 root 运行时恒失败（权限位不生效），与本片无关 |
| 显式 close 返回 Ok、关一个留一个、fd 复用对照、`?` 传播 | 未执行 | 用户源还不能把 listener 从 `Result` 移出（交接清单 C7） |
| `native_sanitizer_tests::conformance::net_listener_program_exports_verified_sanitizer_ir`（单文件/项目两种入口导出 IR；程序含 20 次 bind+drop、`localAddr` 文本、同址重绑的 `AddressInUse` 与 `NetError` 显示） | 1 passed；本机 LLVM 21 clang 按 `check_native_sanitizers.py` 参数构建 ASan（`detect_leaks=0`）与 LSan（`native_lsan_entry.c`） | 两种入口 ASan、LSan 均退出 0、stdout 与 oracle 一致、stderr 为空；`koven.net.tcp_open`／`local_addr`／`close` 均带 `sanitize_address`。尚未接入 CI 脚本 |
| macOS | 通过 | PR #828 在 44a5f5a 的 `Targeted Tests (macos-15)` 运行 `net_listener` 6 项与 `net_values` 3 项全部通过 |
| close/EINTR，Linux 宿主实测（x86_64，内核 6.18，glibc 2.39；3 轮 bind 后作用域结束 drop） | 通过 | strace：每轮 `close(3) = 0`，下一轮 `socket` 复用 fd 3；描述符数字在 close 后才复用 |
| close/EINTR，Linux 故障注入（`strace -e inject=close:error=EINTR`，只对第 3 次起的 socket close 注入） | 通过 | 注入使系统调用不执行、fd 仍打开：每个 fd 只 close 一次、不重试，程序继续，下一轮 `socket` 取得新号 4、5，退出 0。注入模拟的是“EINTR 且未释放”，与 Linux 实际语义（EINTR 时 fd 已释放）不同，只证明不重试 |
| close/EINTR，macOS arm64 | 未执行 | 没有 macOS 宿主；CI 只跑通过/失败，不采集 fd 状态 |
| 本片程序与 `net.ko` 逐函数路由 | 全部 Refine | 本地插桩（不提交）观察 |
| C8（2026-12-13，main aa33e311c 上）：`cargo test -p lang-frontend --test net_frontend_types` | 7 passed | 子借用结束后父 owner 可再借再关；借来 token 被消费、返回、重包装为 L0133，非 own 方法取字段为 L0132，关闭后再借为 L0131 |
| C8：`cargo test -p lang-codegen --lib net_` | 4 passed | `LocalAddr` 的 token loan 已归还时 LoanInactive；借用未归还就 close 为 OwnerLoanConflict；共享数组、独占 token、Long 结果为合同错误 |
| C8：`cargo test -p lang-cli --test native_cli net_` | 10 passed | 新增 `local_addr_borrow_ends_and_the_listener_stays_usable`：借用形参内连读两次、调用方再读、显式 close、同端口重绑，`RLIMIT_NOFILE=32` 下 64 轮全成功 |
| C8：`cargo test -p lang-frontend`；`-p lang-codegen --lib`；`-p lang-lsp -p lang-std -p lang-codegen-kernel` | 4549／4126／343 passed | — |
| C8：验收程序逐函数路由 | 23 个函数全部 Refine | 本地插桩（不提交）观察 |

### CI 证据回填（2026-12-20，文档收尾复核）

只读 GitHub Actions 记录，不改代码；作业日志按测试名逐条核对。

| 验收项 / 命令（目标与过滤器） | 结果（实际测试数） | 未运行原因 / 复用证据 |
|---|---|---|
| main `8b2ae43a5`（PR #913 合入）`Targeted Tests (macos-15)` | `net_listener` 12、`net_stream` 6、`net_stream_ipv6` 2、`net_values` 3 等 `net_*` 72 passed，1 ignored（`net_scope_ipv6` 单独一步通过） | run 50176867538，job 154740410280，2026-12-17 |
| main `8b2ae43a5` `Targeted Tests (ubuntu-26.04)` | `net_*` 91 passed，1 ignored；`conformance::net_listener_program_exports_verified_sanitizer_ir` 通过（只导出，不运行 ASan／LSan） | run 50176867538，job 154740410476，2026-12-17 |
| PR #930 头 `81b81476a`（合入 main `358a87e98`）`Targeted Tests (macos-15)`／`(ubuntu-26.04)` | 同组 `net_listener` 12 例两宿主再次通过（macOS `net_*` 87、Linux 107 passed） | run 50562388973，job 156016486124／156016486134，2026-12-20 |
| bind 失败经 `?` 传播、按数计数的 fd 观察、L0135、NET0 程序的 macOS `leaks`、macOS close/EINTR、Guide 覆盖账本 | 未运行 | main 上无对应测试或记录（§5） |

### 收尾补测（2026-12-20）

补齐 §5 最后 5 项。完整 CI、Kani F6 与 Kernel Prototype 在 `docs/socket-line-closeout` 头 `90d38687b` 全部通过
（CI run 50606195944；Linux job 156152684081，macOS job 156152684049）。

| 验收项 / 命令 | 结果 | 宿主与记录 |
|---|---|---|
| `net_listener::bind_failure_propagates_through_question_mark_without_leaking_on_both_entries` | 通过 | Linux、macOS CI；两入口 `RLIMIT_NOFILE = 32` 下各 100 轮 |
| `net_listener::close_during_an_active_borrow_is_rejected_on_both_entries` | 通过 | Linux、macOS CI；三种借用报 L0135，对照通过 |
| `net_listener::the_shared_net0_programs_print_their_expected_output_on_both_entries` | 通过 | Linux、macOS CI；NET0 程序集 4 个程序的输出 |
| NET0 程序集 ASan／LSan（`run_san_listener` 本机脚本，不入仓） | 8/8 干净 | Linux x86_64 本机，`90d38687b`；CI 只跑导出 `net_listener_programs_export_verified_sanitizer_ir` |
| `net_listener_leaks::net_listener_programs_report_zero_leaks_under_macos_leaks_on_both_entries` | 通过，0 泄漏 | macOS CI |
| close/EINTR 宿主实测，Linux | `result=0 errno=0 interrupted=yes blocked=yes elapsed_ms=200 fd_after=closed(EBADF)`；runtime helper 相同 | CI 步骤「close/EINTR host behaviour record (SPEC-0927)」，ubuntu-26.04 |
| close/EINTR 宿主实测，macOS | 宿主 close `result=-1 errno=4(EINTR)`，runtime helper `result=-6 errno=4(EINTR)`；两者 `elapsed_ms≈210–224`、`fd_after=closed(EBADF)` | 同名步骤，macos-15 |
| Guide 覆盖账本 koven.net 一节 | 已加 | `check_docs.py` 通过 |

## 11. 主干 c073a0695 上的 macOS 定向补验

- 从 `native_cli/net_listener.rs` 取 `local_addr_program` 的 IPv4 和 IPv6 回环输入，分别在同一
  `src/main.ko` 上执行单文件 build 与 `build --project project.toml --entry main`。
  两种入口各两次正常退出，内核分配端口均非零，stderr 为空。`user_source_cannot_reach_the_token`
  的七个拒例在两个入口执行 check 均返回 1，逐项比对诊断码、位置与消息，含 L0131 和 L0135。
- `native_cli net_listener::` 包含在 [1044](../../archive/specs/1044-net3-remaining-timeouts.md) 的 33 项定向测试中。
  [生命周期测试](../../../crates/lang-cli/tests/native_cli/net_listener/lifecycle.rs) 使用进程间握手
  在真实子进程比较打开的描述符集合。旧 owner 的描述符被新监听器复用后，新监听器仍可访问。
  重复绑定经 `?` 返回 AddressInUse，描述符集合不增加。单独关闭与退出作用域后分别核对剩余监听器和基线。
  两种入口的 `leaks --atExit` 均为零泄漏。快照只证明观察点的状态，不能统计中间的调用次数。
- 上述新增用例没有本地 Linux ASan/LSan 结果。旧表的逐函数 Refine 证据只适用于当时的标准源。

### macOS arm64 的 close 观察

`lang-codegen --lib` 定向选择 `listener_close_calls_host_once_even_on_eintr`、
`deadline_saturates_and_the_listener_is_non_blocking` 与
`net_listener_program_exports_verified_sanitizer_ir`，3 项通过。测试驱动把生成的 close 调用
转交计数函数。实际关闭调用一次且返回成功，随后 `F_GETFD` 报 EBADF。关闭前模拟 EINTR
同样只调用一次，返回 Other，描述符仍然打开，由驱动收尾。

另对原始 listener 双入口导出 IR 作仓外计数，每种入口均执行正常关闭、关闭前注入以及实际
关闭后注入，六次输出均符合原有期望。每轮 21 个监听器各释放一次，另有一次绑定失败回收。
关闭前和关闭后注入都会得到 EINTR，均无重试。没有观察到自然发生的 EINTR，不由模拟结果
推断内核被中断时的描述符状态。Linux 实测与注入见 §10。
同驱动 9 项 Rust 回归均返回成功，其中旧 connect-timeout 子模式因积压队列填满后仍未阻塞而跳过。
这里不将该子模式计入通过证据。close 和 close-eintr 两个新增模式均实际执行。

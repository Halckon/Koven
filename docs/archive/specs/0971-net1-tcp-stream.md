# SPEC-0971：NET1 同步 TCP 流

> **性质**：交付合同和验收账本 · **状态**：done · **读取时机**：维护 `TcpStream`、`TcpListener.accept`、NET1 socket 原语或其平台适配时 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | `KOV-P5-NET1` |
| 所属 Phase | 2–5 |
| 语言规范 | 现行 [Guide 13 网络 owner 与 koven.net](../../guide/13-program-runtime-standard-library.md#网络-owner-与-kovennet)（v0.87 启用 NET1，见 [v0.87 启用账本](../migrations/v0.87-enablement.md)）；候选稿为项目文件 `koven/proposals/2026-12-12-net1-tcp-guide-draft.md` §1–§5 |
| 批准依据 | 用户 2026-12-13 确认候选稿 §6.5：Guide 版本号启用时取 main 的下一个空号；IO2 例外扩展到 connect、accept、read、write、shutdownWrite；`NetErrorKind` 公开追加三个 case。候选稿 §0 的 NET0 用户侧验收门禁于 2026-12-14 在候选分支上通过 |
| 前置 Spec | SPEC-0927、SPEC-0932、SPEC-0933、SPEC-0943、SPEC-0935 |
| 前置 ADR | 无 |
| 关联 ADR | [ADR-0045](../../adr/accepted/0045-thread-entry-contract.md)（内建资源类型与平台策略的先例，经 SPEC-0927 沿用） |
| 阻塞项 | 无（macOS 运行与独立泄漏证据均已取得，见 §10） |
| 影响范围 | `lang-frontend`、`lang-codegen`、`lang-cli`、`lang-std` |
| 语言语义变更 | 是（Guide v0.87） |
| 开发分支 | `codex/net1-tcp`（PR #887 合入 36d2ff488）；`codex/net1-followup`（PR #889 合入 c03280185）；`feature/spec-0971-macos-leaks`（macOS 独立泄漏证据） |

前置 Spec 链接：[SPEC-0927](../../specs/active/0927-net0-socket-owner-adapter.md)（NET0 owner、release token 与适配层）、
[SPEC-0932](0932-refine-result-class-and-field-reborrow.md)（C7 MoveOnly Result 的 `?`、C8 借用字段交给受信任入口）、
[SPEC-0933](0933-conditional-resource-result-propagation.md)（条件消费资源接收者与 Result 错误退出）、
[SPEC-0943](0943-conditional-resource-observation.md)（C1 条件消费前的资源获取与可失败借用观察）、
[SPEC-0935](../../specs/active/0935-enum-payload-consume.md)（A2 资源 `when` 分支的消费式匹配）。

## 1. Goal

完成后，`import koven.net.*` 的程序可以在 Linux x86_64 与 macOS arm64 上对数字 loopback 地址
`TcpStream.connect`、`TcpListener.accept`，在得到的流上阻塞地 `read(&buffer)`、`write`、`writeAll`、
`shutdownWrite()`，查询 `localAddr()`／`peerAddr()`，显式 `close()` 或在作用域结束时自动关闭；每个流
与监听器各自持有唯一释放凭据，宿主 close 恰好一次；发送失败返回普通 Err，进程不因 SIGPIPE 终止；
连接拒绝、重置与断管分别报公开的 `ConnectionRefused`、`ConnectionReset`、`BrokenPipe`。

## 2. 背景

SPEC-0927（NET0）交付了 `NetHandle` release token、`TcpListener.bind/localAddr/close` 与
`lang-codegen/src/llvm/runtime/net.rs` 平台适配层，并经 C8 让受信任入口借用 token 而非复制描述符。
候选稿 §0 列出进入 NET1 正式实现的门禁：NET0 用户侧验收（C1/C3/C7/C8 在同一候选上通过）、IPv6
主机预检（#845 合入 d64cd737f）、独占缓冲区与 token 探针、循环栈槽增长缺陷（#858 修复）。截至
2026-12-14 前三项与新增前置均已满足（NET0 用户侧验收在候选分支 `codex/net1-tcp` 上通过；main 上
随 #855 合入复跑），Guide 已于 2026-12-15 以 v0.87 启用。

NET1 不新增编译路径：沿用普通 Unit → SSA Refine、单一 `Operation::Net` 与授权标准源
`koven/net/net.ko`，只追加隐藏原语、runtime helper 与公开 Koven 源码表面。

## 3. 范围与需求

分三步在 `codex/net1-tcp` 上交付，各步独立验收；三步完成后以 Guide v0.87 启用。

### 3.1 第 1 步（已完成，提交 `eaf9e8f21`）

- **公开表面**（`net.ko`，Guide v0.87 启用）：
  - `TcpStream`：只持有私有 `NetHandle` 字段的 value class，与 `TcpListener` 同为 MoveOnly 资源；用户不能
    构造、解构或命名 token。
  - `TcpStream.connect(addr: SocketAddr): Result<TcpStream, NetError>`（companion）：失败时
    `NetError.operation` 为 `TcpStream.connect`，`endpoint` 为请求目标。
  - `TcpListener.accept(): Result<TcpStream, NetError>`：借用接收者，只把 `this.handle` 共享借给私有
    `netAcceptStream`；新描述符立即经 `netAdopt` 收为独立 token。失败时 operation 为
    `TcpListener.accept`，`endpoint` 为 null。关闭监听器不影响已接受的流。
  - `TcpStream.close(): Result<Unit, NetError>`：`own` 接收者，解构后把 token 交给 `netClose`，与
    `TcpListener.close` 同一合同（Ok/Err 均消费、不重试）。
- **隐藏原语**（`name_resolution/model/net.rs` 的源私有符号，只在授权源内解析；`text_primitive.rs` 签名）：
  - `netTcpConnect(high: Long, low: Long, familyPort: Int): Long`：地址编码同 `netTcpOpen`；返回描述符
    或负状态码，失败时入口内已关闭描述符。SSA 为 `NetCall::TcpConnect`，三个标量值操作数。
  - `netAccept(handle: NetHandle): Long`：共享借用监听 token（不消费、不独占），返回新描述符或负状态码。
    SSA 为 `NetCall::Accept { handle: loan }`，verifier 要求 loan 为 Shared、调用时活跃，结果为 Long；
    LLVM 适配层经该 loan 读出描述符，helper 不保留它。
  - 两个原语的所有权效果与类型破坏有 verifier 单测（`connect-int-result`、`accept-int-result`）；用户源
    命名 `netTcpConnect`／`netAccept` 报 L0080；关闭后再 accept 报 L0131。
- **runtime helper**（`runtime/net/stream.rs`，按代码实际行为）：
  - `i64 koven.net.tcp_connect(i64 high, i64 low, i32 family_port)`：与 `tcp_open` 共用 `encode_endpoint`
    （family 不是 4 或 6 直接返回 InvalidInput）。`socket` 在 Linux 用 `SOCK_STREAM | SOCK_CLOEXEC` 原子
    设置 CLOEXEC；macOS 用 `SOCK_STREAM`，随后 `fcntl(F_SETFD, FD_CLOEXEC)` 与
    `setsockopt(SOL_SOCKET, SO_NOSIGPIPE, 1)`，任一失败进入清理块。只调用一次 `connect`；返回负值时
    （含 EINTR）进入清理块：先按 errno 取状态码，再 `close` 尚未发布的描述符（不检查其结果、不重试），
    返回该状态码；不在同一 fd 重发 connect，也不新建第二次连接。`socket` 本身失败时直接返回状态码，
    无描述符可关。成功返回描述符。
  - `i64 koven.net.accept(i64 fd)`：Linux 调 `accept4(fd, NULL, NULL, SOCK_CLOEXEC)`，macOS 调
    `accept(fd, NULL, NULL)`。返回负值且 errno 为 EINTR 时回到同一次 accept 重试；其他 errno 按状态码
    返回。成功后 macOS 对新描述符补 `FD_CLOEXEC` 与 `SO_NOSIGPIPE`，配置失败时先取状态码再关闭新描述符
    并返回；Linux 已由 `accept4` 原子设置，不生成配置代码。不取对端地址。
  - 两个 helper 都不改进程级信号配置；第 1 步没有发送路径，Linux 的 `MSG_NOSIGNAL` 属第 2 步。
  - 第 1 步提交时错误分类沿用 NET0 的 `status_from_errno` 表，连接被拒报 `Other`；第 3 步已改为
    `ConnectionRefused`（§3.3）。
- **未发布窗口**：描述符只以整数存在于授权源 `netTcpConnect`／`netAccept` 返回到 `netAdopt` 之间的
  直线代码中，这段没有可失败步骤；失败分支不持有活 token。适配层与 token 不会各关一次。

### 3.2 第 2 步（已实施）：读写、半关闭与端点查询

按候选稿 §1、§2、§3 与 §5.1 交付 `TcpStream.read(inout buffer: Array<UByte>): Result<Int, NetError>`、
`write(bytes: Array<UByte>): Result<Int, NetError>`、`writeAll(bytes: Array<UByte>): Result<Unit, NetError>`、
`shutdownWrite(): Result<Unit, NetError>`、`localAddr()` 与 `peerAddr()`（均为 `Result<SocketAddr, NetError>`）。

- 原语一律借用 token（仿 `netLocalAddr`／`netAccept`），不复制描述符；`read` 独占借用调用方数组，`write`
  共享借用数组；入口不保留指针、不替换数组、不改变长度。实际原语（`text_primitive.rs` 签名，SSA 为同名
  `NetCall`，verifier 要求 token 为活跃 Shared loan）：
  - `netRead(handle: NetHandle, inout raw: Array<UByte>): Long`（`NetCall::Read`，数组为 Exclusive loan）；
  - `netWrite(handle: NetHandle, bytes: Array<UByte>, offset: Int): Long`（`NetCall::Write`，数组为 Shared loan，
    偏移为 Int 值）；
  - `netShutdownWrite(handle: NetHandle): Int`（`NetCall::ShutdownWrite`）；
  - `netPeerAddr(handle: NetHandle, inout raw: Array<UByte>): Int`（`NetCall::PeerAddr`，与 `netLocalAddr` 同一合同）。
- runtime helper 在 `runtime/net/io.rs`：`i64 koven.net.read(i64 fd, ptr data, i64 length)`、
  `i64 koven.net.write(i64 fd, ptr data, i64 length, i32 offset)`、`i32 koven.net.shutdown_write(i64 fd)`；
  `koven.net.peer_addr` 与 `local_addr` 共用 `define_address_query`，只把 getsockname 换成 getpeername。
  `writeAll` 的循环在 `net.ko`（`netWriteEvery`）：每次以已确认进度为偏移调用 `netWrite`，失败归到
  `TcpStream.writeAll`。偏移越界（负或大于长度）返回 InvalidInput；宿主计数为 0 或超过请求长度返回 Other。
- **读**：非空数组 `Ok(n)` 满足 `0 ≤ n ≤ buffer.size`，只覆盖前 `n` 个元素；`Ok(0)` 表示对端有序结束；
  连接重置为 Err，不当 EOF。空数组直接 `Ok(0)`，不调用宿主。Err 时数组不变；直接写入无法证明这一点
  时内部分段暂存、仅成功时提交，不允许写入后才因可预检的长度问题返回 Err。
- **写**：空数组 `write` 返回 `Ok(0)`、`writeAll` 返回 `Ok(Unit)`，均不调用宿主。非空 `write` 可短写，
  宿主零进度映射为 Err。`writeAll` 只推进已确认成功的字节数，每次只提交剩余后缀；内部发送失败的
  `NetError.operation` 归到 `TcpStream.writeAll`。不公开偏移量重载，不承诺零复制或无分配。
- **信号**：Linux 每次 send 带 `MSG_NOSIGNAL`；macOS 依赖第 1 步已在每个流上设置的 `SO_NOSIGPIPE`。
  不修改进程级信号配置。
- **重试**：`recv`/`send` 只在宿主未交付任何数据的 EINTR 上重试；已返回非零计数即提交进度。成功回报
  先验证 `0 ≤ n ≤ 请求长度` 再转成 `Int`。
- **半关闭**：`shutdownWrite()` 为 `shutdown(SHUT_WR)`，不消费 owner、不代替 close；之后仍可读，发送
  非空数据失败。不保证重复调用返回 Ok。
- **端点**：`localAddr()`／`peerAddr()` 一次宿主查询读出完整地址（与 `netLocalAddr` 同一数组编码），
  非零 IPv6 scope 返回 `Unsupported` 且不关闭流。`netReadLocalAddr` 改为由调用方传入接口全名
  （`TcpListener.localAddr`／`TcpStream.localAddr`）；`peerAddr` 失败为 `TcpStream.peerAddr`。

### 3.3 第 3 步（已实施）：公开错误分类

`NetErrorKind` 公开追加 `ConnectionRefused`、`ConnectionReset`、`BrokenPipe`，分别对应 ECONNREFUSED、
ECONNRESET、EPIPE；`net.ko` 的 `netStatusError` 与 runtime 状态码表同步追加。ECONNABORTED、ENOTCONN、
EHOSTUNREACH、ENETUNREACH 及其他未冻结 errno 仍报 `Other`。映射在 Spec 冻结前用受控拒绝和断链证据
在两宿主上确定；原始 errno 与描述文本不作分支合同。[v0.87 启用账本](../migrations/v0.87-enablement.md)已写明本次追加，用户对
`NetErrorKind` 的穷尽 `when` 应保留 `else`。

实施：三个 case 追加在 `Other` 之后（既有 case 序号不变），runtime 状态码 -7／-8／-9 与之一一对应
（`status_from_errno` 表）；描述文本分别为 `connection refused`、`connection reset by peer`、`broken pipe`。
Linux 证据：无监听端口的 connect 得 ECONNREFUSED；对端以 `SO_LINGER(1, 0)` 关闭后阻塞 read 得 ECONNRESET；
本端 `shutdownWrite` 后 send 得 EPIPE（strace 确认，带 `MSG_NOSIGNAL`）。macOS 证据待 CI。

## 4. 非目标

DNS、地址族自动切换、IPv4-mapped 连接与 IPv6 zone/scope；超时、deadline、取消（待 `koven.time.Duration`／Z2）；
读半关闭与带范围的写入重载；UDP（NET2）；非阻塞或异步 IO；把描述符暴露给用户或用户 FFI；Windows；
在本 Spec 内启用 Guide 或决定 Guide 版本号；修复 §9 所列 SPEC-0943／SPEC-0935 的条件资源形状边界。

## 5. 验收标准

第 1 步：

- [x] `native_cli net_stream` 在真实回环上覆盖握手、监听器先于流关闭、作用域结束释放、连接被拒（`Other`）
      且关闭未发布 socket、循环 accept 与显式 close、借用监听器 accept 与按值返回流、提前返回与条件关闭。（Linux）
- [x] 描述符释放：低 `RLIMIT_NOFILE` 下 100 轮不触 EMFILE；strace 观察每个描述符恰好 close 一次。（Linux）
- [x] 用户源命名 `netTcpConnect`／`netAccept` 报 L0080；`netAccept` 只共享借用，关闭后再 accept 报 L0131；
      verifier 拒绝 `TcpConnect`／`Accept` 的错误结果类型。
- [x] macOS arm64 上 `net_stream` 全部通过（`SOCK_STREAM` + `FD_CLOEXEC` + `SO_NOSIGPIPE` 路径；PR #887 CI `Targeted Tests (macos-15)`）。
- [x] `borrow_result_kernel_kani` 原语签名证明扩到 37 个原语（标签 33–36 为 NET1；PR #887 CI `F6 Kani (lang-frontend rest)`
      运行 `verify_text_primitive_signatures_exhaustive` 通过）。

第 2 步：

- [x] 单文件／项目入口的双向字节流，精确长度循环累计（`native_cli net_stream_io`，Linux）。macOS 已过（PR #887 CI）。
- [x] 哨兵验证短读只覆盖前 `n` 个元素；Err 时数组整块不变（`net_stream_faults` 以 LD_PRELOAD 让 recv 返回
      ECONNRESET／EIO）；空读、空写不调用宿主；EOF 为非空数组 `Ok(0)`。（Linux）
- [x] 半关闭：一方 `shutdownWrite`、对端读尽到 EOF，反向仍可读写，关写后发送得到 Err。（Linux）
- [x] 测试进程线程并发读校验 4 MiB `writeAll` 的内容与总量；短写、零进度、部分进度后 Err 的受控适配层测试
      （`net_stream_faults`：短写只重发剩余后缀，零进度立即 Err 不空转，部分进度后按 errno 分类）。（Linux）
- [x] SIGPIPE：默认 SIGPIPE 处置的子进程在对端关闭后得到普通 Err、未因信号退出；connect 与 accept 得到的流
      分别验证。（Linux）
- [x] `localAddr`／`peerAddr` 与宿主一致（两端端口交叉一致）；`[::1]` 连通（`net_stream_ipv6`；本机无 IPv6 时报
      environment blocked，PR #889 CI 在 macOS 与 Ubuntu 上通过）。
- [x] 新原语的类型破坏有 verifier 单测（`peer-long-result`、`read-int-result`、`write-exclusive-bytes`、
      `write-long-offset`、`shutdown-long-result`）；用户源命名四个新原语报 L0080。
- [x] Linux ASan/LSan（11 个程序单文件与项目入口导出 IR，ASan、LSan 均无报告，见
      `net_stream_programs_export_verified_sanitizer_ir`）；macOS 独立泄漏证据：同一组程序在 macOS 上以
      `/usr/bin/leaks --atExit` 运行两种入口，均报 0 泄漏（`net_stream_leaks`，CI run 49587092227
      `Targeted Tests (macos-15)`）。

第 3 步：

- [x] 受控无监听端点得到 `ConnectionRefused`；受控重置与断管分别得到 `ConnectionReset`、`BrokenPipe`
      （Linux 已过：`refused_connect_reports_connection_refused_and_closes_its_socket`、
      `a_reset_from_the_peer_reports_connection_reset`、`writing_after_shutdown_write_reports_broken_pipe_on_both_entries`；
      macOS 已过：PR #887 CI `Targeted Tests (macos-15)`）。
- [x] 未冻结 errno 仍为 `Other`（表中只追加三项）；连接被拒用例改为断言新分类。

## 6. 技术方案与边界

- frontend：`register_net_names` 追加隐藏符号；`StandardPrimitiveKind` 新增 `NetTcpConnect`、`NetAccept`
  与第 2 步的 `NetRead`、`NetWrite`、`NetShutdownWrite`、`NetPeerAddr`，授权只认 `primitive_sources.net`。
- codegen：`NetCall` 追加形态；refine 在 `scalar_text.rs` 的标量原语 build 中接入（connect 读出标量，
  accept 以 loan 交付）；verifier 的操作合同与所有权效果同步；兼容路径不接。
- runtime：系统调用只在 `runtime/net.rs` 及其子模块 `runtime/net/stream.rs`、`runtime/net/io.rs` 声明与调用，按 Z3 不开放
  用户 FFI；每个 helper 写平台无关的合同注释。捕获主错误后再清理，清理错误不覆盖主错误。
- std：`koven/net/net.ko` 只用今天能走 Refine 的形状（同 SPEC-0927 §3 的标准源写法约束：不插值 Display
  值、无带活 owner 的条件提前返回）。

## 7. 实施计划

1. [x] 第 1 步：`TcpStream` 类型、`connect`／`close`、`TcpListener.accept`、`netTcpConnect`／`netAccept`、
   `koven.net.tcp_connect`／`koven.net.accept` → 验证：`native_cli net_stream`、`net_frontend_types`、`net_operation_tests`
2. [x] 第 1 步 macOS 证据 → 验证：CI `macos-15` 定向运行 `net_stream`（PR #887 CI）
3. [x] 第 2 步：读写、全写、半关闭、端点查询 → 验证：§5 第 2 步条目（未勾项见 §5）
4. [x] 第 3 步：公开三个错误 case → 验证：§5 第 3 步条目（macOS 已过，PR #887 CI）
5. [x] 同步 Architecture（`ssa-codegen-runtime.md`）与本 Spec 验收记录，Guide v0.87 启用（用户 2026-12-15「启用 Guide」） → 验证：`check_docs.py`

## 8. 提交计划

| 顺序 | 提交边界 | 建议提交信息 |
|---|---|---|
| 1 | 第 1 步（已提交 `eaf9e8f21`） | `net: add TcpStream connect/close and TcpListener.accept (NET1 step 1)` |
| 2 | 第 2 步原语、runtime 与 native 测试 | `feat(net): TcpStream 读写、半关闭与端点查询 (SPEC-0971)` |
| 3 | 第 3 步错误分类 | `feat(net): NetErrorKind 追加连接拒绝、重置与断管 (SPEC-0971)` |
| 4 | Guide v0.87 启用 | `docs(guide): 启用 v0.87 的同步 TCP 流并冻结 v0.83`；合入 main 时继承基础改为 v0.84，见启用账本 |

## 9. 未决问题

- Guide 版本号：取 v0.87（v0.84–v0.86 已被打开的 PR 使用）；合入 main 前若被占用，按惯例顺延改号。

### 已知边界（依赖其他 Spec，不是 NET1 缺陷）

以下形状在真实 NET1 写法中编不过，报 `ownership analysis contains deferred codegen facts`，无诊断码。
程序与 strace 计数见项目文件 `koven/reviews/2026-12-14-net1-step1-c1-shapes.md` 与
`koven/reviews/2026-12-14-pr879-check.md`。`net_stream` 只覆盖已支持的形状。

| 形状 | 归属 | 说明 |
|---|---|---|
| 同一函数持有两个及以上资源，其中一个按条件关闭（两个监听器；监听器 + 流；两个 if 各关一个；先按条件关监听器） | SPEC-0943（C1） | NET1 服务端／客户端函数的基本形状；对照：函数内只有一个流、地址作参数时通过 |
| 条件转移前后的普通 `val` 声明（如 if 前 `val addr = listener.localAddr()?`、if 后再声明 `val`） | SPEC-0943（C1） | 已知缺口，见项目文件 `koven/reviews/2026-12-14-pr855-recheck.md` 的 v8/v11 |
| 同一 unit 任何位置插值 Display 值（含从未调用的函数），整个 unit 的条件资源证明回退 | SPEC-0943（C1） | 影响面最大；`net.ko` 因此不插值 Display 值，`net_stream` 的程序也不插值 `NetError` |
| 从已窄化 Result 移出资源的 if/else 写法（`if (r is Ok) { val l = r.success; … } else { … }`） | SPEC-0935（A2） | #879 只放行函数块最后一条直接的 Unit `when`；`when` 写法（含 Err 分支插值 `${r.error}`）已通过 |
| `when` 之后还有语句、subject 为局部 Result | SPEC-0935（A2） | 0935 只放行 owned 枚举形参作 subject 时的静态输出后续 |

已能使用的对照形状：循环内 connect + accept 后无条件 close；if 内提前 return、活着的流由析构关闭；借用
监听器的 `serveOnce(listener)`；从函数按值返回 `TcpStream`；监听器先于已接受的流关闭。C4、C9 按
2026-12-13 决定单列，不在本片。

## 10. 验证记录

| 验收项 / 命令（目标与过滤器） | 结果（实际测试数） | 未运行原因 / 复用证据 |
|---|---|---|
| 第 1 步：`cargo test -p lang-cli --test native_cli net_stream` | 6 passed（Linux x86_64） | `connect_accept_and_close_each_owner_on_both_entries`、`streams_dropped_at_scope_end_release_their_descriptors`、`refused_connect_reports_other_and_closes_its_socket`、`accept_in_a_loop_with_explicit_close_on_both_entries`、`accept_through_a_borrowed_listener_and_return_a_stream`、`early_return_and_conditional_close_release_every_stream` |
| 第 1 步：strace 计数宿主 close | 每个描述符恰好 close 一次 | Linux；C1 形状对照 `d0_combo_no_display_passes` 100 轮 close 403 次 = 1 + 200 + 200 + 运行时 2 |
| 第 1 步：合流 `codex/net1-tcp` 956fbae14（main 6aa7ab03f + #879 23b8ad3bc） | NET1 第 1 步测试与 C1 形状结果与合流前一致；frontend 4564、codegen 4133、lang-cli 777 passed | 全量只剩 5 项已知环境失败（root 2、IPv6 3）；见项目文件 `koven/reviews/2026-12-14-pr879-check.md` |
| 第 1–3 步：macOS arm64 `native_cli net_` | 通过 | PR #887 CI `Targeted Tests (macos-15)`：net_stream、net_stream_io 与 net_ipv6_preflight 全部 ok |
| `borrow_result_kernel_kani` 37 个原语 | 通过 | PR #887 CI `F6 Kani (lang-frontend rest)` |
| 第 2 步：读写、全写、半关闭、端点、SIGPIPE | 通过（Linux、macOS） | `net_stream_io`；Linux strace 确认每个描述符只 close 一次 |
| 受控短写、零进度、部分进度后出错、读失败不改缓冲区 | 4 passed（Linux） | `net_stream_faults`，LD_PRELOAD 包装 send／recv |
| Linux ASan／LSan | 11 个程序 × 单文件／项目，均无报告 | `native_sanitizer_tests::conformance::net_stream_programs_export_verified_sanitizer_ir` 导出 IR；另手动跑 RST 重置与 4 MiB 全写程序亦无报告 |
| `[::1]` 连通 `net_stream_ipv6` | 2 passed（macOS、Ubuntu CI） | 本机无 IPv6 报 environment blocked；PR #889 CI |
| macOS 独立泄漏：`native_cli net_stream_leaks` | 3 passed（macOS arm64） | 11 个程序 × 单文件／项目入口在 `leaks --atExit` 下均 0 泄漏；`leaks` 无法检查进程时测试以 environment blocked 失败而非通过；CI run 49587092227 `Targeted Tests (macos-15)`（workflow_dispatch） |
| 合入 main 后：`net_stream_leaks` 改用共用的 `macos_leaks` 模块 | 待 PR CI（macOS） | 报告切分、判定与 `leaks` 运行逻辑移到 `native_cli/macos_leaks.rs`（NET2 `net_udp_leaks` 同用），`net_stream_leaks` 只保留程序集与同名 macOS 测试 `net_stream_programs_report_zero_leaks_under_macos_leaks_on_both_entries`（11 个程序 × 两个入口、条件关闭只走单文件入口，语义不变）及一个全平台程序集自检；解析器自检改由 `macos_leaks` 的 2 个测试承担。上一行 CI run 49587092227 是重构前的版本，本 PR 的 macOS CI 重新运行 |
| 第 3 步：`ConnectionRefused`／`ConnectionReset`／`BrokenPipe` 两宿主映射 | 通过（Linux、macOS） | 部分进度后 EPIPE／ECONNRESET 的分类另由 `net_stream_faults` 覆盖 |

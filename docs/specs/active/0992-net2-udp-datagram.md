# SPEC-0992：NET2 同步未连接 UDP

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护 `UdpSocket`、`Datagram`、NET2 socket 原语或其平台适配时 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-P5-NET2` |
| 所属 Phase | 2–5 |
| 语言规范 | 现行 [Guide 13 网络 owner 与 koven.net](../../guide/13-program-runtime-standard-library.md#网络-owner-与-kovennet)（v0.93 启用 NET2，见 [v0.93 启用账本](../../archive/migrations/v0.93-enablement.md)）；候选稿为项目文件 `koven/proposals/2026-12-15-net2-udp-guide-draft.md` §1–§5（审阅基线 main `389c4a5f8`，Guide v0.90） |
| 批准依据 | 用户 2026-12-16「按建议来」：采用候选稿 §6 五项推荐（只做未连接 UDP；`receiveFrom(&buf): Result<Datagram, NetError>` 与 `sendTo` 返回 `Result<Unit, NetError>`；截断只报 `truncated`、空数组 `InvalidInput` 不取走报文、来源不可表示时数组可能已被覆盖；不新增公开 `NetErrorKind` case；IO2 例外扩展到 udp_open、sendTo、receiveFrom，无超时先交付，E3 五类形状不作门禁）。Guide 版本号启用时取 main 的下一个空号。2026-12-16 用户确认「启用并合入」，启用时 main 为 v0.92，取 v0.93 |
| 前置 Spec | SPEC-0927、SPEC-0971 |
| 前置 ADR | 无 |
| 关联 ADR | [ADR-0045](../../adr/accepted/0045-thread-entry-contract.md)（内建资源类型与平台策略的先例，经 SPEC-0927 沿用） |
| 阻塞项 | 无 |
| 影响范围 | `lang-frontend`、`lang-codegen`、`lang-cli`、`lang-std` |
| 语言语义变更 | 是（Guide v0.93） |
| 开发分支 | `feature/net2-udp`（第 1、2 步与 Guide v0.93 启用，尚未开 PR） |

前置 Spec 链接：[SPEC-0927](0927-net0-socket-owner-adapter.md)（NET0 owner、release token 与适配层）、
[SPEC-0971](0971-net1-tcp-stream.md)（NET1 TCP 流：借用 token 的原语形态、独占缓冲区借用、错误分类表）。

## 1. Goal

完成后，`import koven.net.*` 的程序可以在 Linux x86_64 与 macOS arm64 上对数字地址
`UdpSocket.bind`（端口 0 由宿主分配），查询 `localAddr()`，用 `sendTo(bytes, addr)` 把整个数组作为一个
数据报发出，用 `receiveFrom(&buffer)` 阻塞取走一个数据报并得到 `Datagram(count, source, truncated)`，
显式 `close()` 或在作用域结束时自动关闭；每个 socket 持有唯一释放凭据，宿主 close 恰好一次。

## 2. 背景

NET0（SPEC-0927）交付了 `NetHandle` release token 与 `runtime/net.rs` 适配层，NET1（SPEC-0971）在同一
`Operation::Net` 上加入借用 token 的流原语与独占数组借用，Guide v0.87 启用。候选稿 §0 的 NET2 门禁中，
前置资源合同已满足；双独占借用原语在第 2 步前做最小探针（§3.2，结果：可直接使用）；IPv6 与 macOS 证据
待 CI；E3 形状按用户决定不作门禁（§9）。

NET2 不新增编译路径与语法、不新增诊断码：沿用普通 Unit → SSA Refine、单一 `Operation::Net` 与授权
标准源 `koven/net/net.ko`，只追加隐藏原语、runtime helper 与公开 Koven 源码表面。

## 3. 范围与需求

分两步在 `feature/net2-udp` 上交付（候选稿 §5.5 第 1、2 步）；第 3 步（两宿主错误分类证据与 Guide 启用）
已完成：两宿主证据见 §5，Guide v0.93 启用。

### 3.1 第 1 步（已实施）：`UdpSocket` 资源本体

- **公开表面**（`net.ko`，Guide v0.93）：
  - `UdpSocket`：只持有私有 `NetHandle` 字段的 value class，与 `TcpListener`、`TcpStream` 同为 MoveOnly
    资源，复用同一 drop glue 与 `netClose`；用户不能构造、解构或命名 token。
  - `UdpSocket.bind(addr: SocketAddr): Result<UdpSocket, NetError>`（companion）：失败时 operation 为
    `UdpSocket.bind`，`endpoint` 为请求地址。
  - `UdpSocket.localAddr(): Result<SocketAddr, NetError>`：经 `netReadLocalAddr` 共享借用 token，operation
    为 `UdpSocket.localAddr`。
  - `UdpSocket.close(): Result<Unit, NetError>`：`own` 接收者，Ok 与 Err 均消费，同 `TcpListener.close`。
- **隐藏原语**：`netUdpOpen(high: Long, low: Long, familyPort: Int): Long`，地址编码与返回同
  `netTcpOpen`；SSA 为 `NetCall::UdpOpen`，三个标量值操作数，结果 Long。用户源命名报 L0080。
- **runtime helper**（`runtime/net.rs` 的 `define_open`，与 `tcp_open` 共用）：
  `i64 koven.net.udp_open(i64 high, i64 low, i32 family_port)`。Linux `socket(SOCK_DGRAM | SOCK_CLOEXEC)`；
  macOS `SOCK_DGRAM` 后 `fcntl(F_SETFD, FD_CLOEXEC)`（非原子，同 NET1 说明），并设 `SO_SNDBUF = 65535`：macOS 的 UDP
  发送缓冲默认为 `net.inet.udp.maxdgram`（CI 实测 65507 字节报文得 EMSGSIZE），抬高后 IPv4 上限与 Linux 一致；该调整不对用户公开。IPv6 设 `IPV6_V6ONLY = 1`。
  **不设 `SO_REUSEADDR`**（两个都设该选项的 UDP socket 能绑定同一端点），也不设 `SO_NOSIGPIPE`、不 listen。
  任一步失败先按 errno 取状态码，再关闭未发布的描述符。

### 3.2 第 2 步前置：双独占借用原语探针（已完成，直接采用）

`receiveFrom` 需在一次宿主调用里同时写调用方数组和地址数组。探针把 `exclusive_operand` 扩为
`NetReceiveFrom` 的下标 1、2，并在 SSA `NetCall::ReceiveFrom { handle, buffer, raw }` 中给两个 Exclusive
loan。结果：frontend 原语表按形参逐个映射为 `inout`，Refine 为每个 `&` 实参各建一个独占 loan，所有权
verifier 的通用借用冲突规则已拒绝同一数组的第二个独占借用（frontend L0135，SSA `BorrowConflict`），无需
其他改动；`net.ko` 的 `netReceiveDatagram` 正常走 Refine。因此**不采用**候选稿 §5.1 的暂存退路，决定 3(c)
保持「来源地址不可表示时数组前缀可能已被覆盖」的明文例外。verifier 另要求两个 loan 不是同一个 LoanId。

### 3.3 第 2 步（已实施）：`Datagram`、`sendTo` 与 `receiveFrom`

- **公开表面**（`net.ko`）：
  - `value class Datagram(val count: Int, val source: SocketAddr, val truncated: Boolean)`：自动 Equatable，
    不实现 Display；构造器公开。
  - `UdpSocket.sendTo(bytes: Array<UByte>, addr: SocketAddr): Result<Unit, NetError>`：整个数组作为一个
    数据报；空数组发出零长度数据报。目标端口 0 在 `net.ko` 内返回 `InvalidInput`（描述
    `destination port is 0`），不调用宿主。失败的 operation 为 `UdpSocket.sendTo`，`endpoint` 为目标地址。
  - `UdpSocket.receiveFrom(inout buffer: Array<UByte>): Result<Datagram, NetError>`：空数组在 `net.ko` 内返回
    `InvalidInput`（描述 `receive buffer is empty`），不调用宿主、不取走报文。失败的 operation 为
    `UdpSocket.receiveFrom`，`endpoint` 为 null。
- **隐藏原语**（`text_primitive.rs` 签名，SSA 为同名 `NetCall`）：
  - `netSendTo(handle: NetHandle, bytes: Array<UByte>, high: Long, low: Long, familyPort: Int): Long`：token 与
    数组均为 Shared loan，地址三元组为值；结果为发送计数或负状态码。这是第一个 5 个形参的原语，
    `borrow_result_kernel_kani` 的形参上界由 3 改为 5（展开界 4 → 6）。
  - `netReceiveFrom(handle: NetHandle, inout buffer: Array<UByte>, inout raw: Array<UByte>): Long`：token 为
    Shared loan，两个数组为互不相同的 Exclusive loan；`raw` 为 20 字节，`raw[0..19)` 为来源端点（同
    `netLocalAddr` 编码），`raw[19]` 为截断标志。
- **runtime helper**（`runtime/net/datagram.rs`，平台无关合同写在模块注释）：
  - `i64 koven.net.send_to(i64 fd, ptr data, i64 length, i64 high, i64 low, i32 family_port)`：目标端点编码同
    `tcp_open`。先 getsockname 取本端地址族，与目标族不同即返回 InvalidInput、不调用 sendto（Linux 的
    IPv4 socket 发往 IPv6 报 EAFNOSUPPORT，仅 IPv6 socket 发往 IPv4 报 ENETUNREACH，宿主分类不一致，
    故统一前置判断）。一次 sendto，只在 EINTR 时重试；长度 0 也调用宿主并传有效非空指针。返回值等于
    length 为成功；其他非负计数为 Other，不补发。EMSGSIZE → 内部状态 -10（`net.ko` 归 InvalidInput，
    描述 `datagram too large`），EAFNOSUPPORT → InvalidInput，其余同公共表。
  - `i64 koven.net.receive_from(i64 fd, ptr data, i64 length, ptr raw, i64 raw_length)`：length ≤ 0 或
    raw_length < 20 时不调用宿主。一次 `recvmsg`（单个 iovec 指向调用方数组，`msghdr` 布局取自 `libc`
    结构体偏移），只在 EINTR 时重试。成功先验证 `0 ≤ n ≤ length`（越界为 Other），再写
    `raw[19] = (msg_flags & MSG_TRUNC) != 0`，来源长度不足为 Other，地址族不是 IPv4/IPv6 或 IPv6 scope
    非零为 Unsupported，否则按 `local_addr` 编码写 `raw[0..19)` 并返回 n。不使用 `recv(..., MSG_TRUNC)`
    的 Linux 扩展，不报告原报文长度。
  - `local_addr` 与 `receive_from` 共用 `emit_raw_address`（由原 `define_address_query` 提取，行为不变）。
- **错误分类**：不新增公开 case；`status_from_errno_with` 允许单个 helper 追加局部覆盖。
  `ConnectionRefused`／`ConnectionReset`／`BrokenPipe` 在未连接 UDP 上不应出现（Linux 实测无挂起错误）。
- **阻塞**：所有接口同步阻塞，`receiveFrom` 在没有报文时永远阻塞；无超时、取消或非阻塞模式。

## 4. 非目标

连接式 UDP（`connect`／`send`／`receive`／`peerAddr`）；组播、广播（不设 `SO_BROADCAST`）、IPv6 zone/scope；
DNS 与地址族自动切换；超时、deadline、取消（待 `koven.time.Duration`／Z2）；`SO_REUSEADDR`／`SO_REUSEPORT`
等平台选项与缓冲区大小调节；带偏移或范围的发送重载；批量收发；跨线程转移 socket；报告原报文长度；
把描述符暴露给用户或用户 FFI；Windows；修复 §9 所列条件
资源形状边界。

## 5. 验收标准

第 1 步：

- [x] 单文件／项目入口：bind 回环端口 0、`localAddr` 读回 127.0.0.1 与非零端口、显式 close 返回 Ok
      （`native_cli net_udp::bind_local_addr_and_close_on_both_entries`，Linux）。
- [x] 描述符释放：低 `RLIMIT_NOFILE`（32）下作用域结束关闭 200 轮、显式 close 200 轮均不触 EMFILE；
      strace 观察 200 个 `socket(AF_INET, SOCK_DGRAM|SOCK_CLOEXEC)` 对应 200 次成功 close（另 2 次为运行时启动）。（Linux）
- [x] 同一端点第二次 bind 得 `AddressInUse`，`endpoint` 为请求地址（单文件／项目）；宿主 UDP socket 占住端口时
      100 次 bind 失败不留描述符；非本机地址得 `AddressNotAvailable`。（Linux）
- [x] 用户源命名 `netUdpOpen`／`netSendTo`／`netReceiveFrom` 报 L0080；verifier 拒绝 `UdpOpen` 的错误结果类型。
- [x] macOS arm64 上 `net_udp` 6 例通过（`SOCK_DGRAM` + `FD_CLOEXEC` 路径；CI run 49707600173 `Targeted Tests (macos-15)`）。
- [x] IPv6：`[::1]:0` 绑定与 v6-only（`native_cli net_udp_ipv6`；本机无 IPv6 报 `environment blocked:`，CI run 49707600173 在 macOS 与 Ubuntu 上通过）。

第 2 步：

- [x] 双独占借用探针通过，直接写入调用方数组（§3.2）；frontend 拒绝同一数组作两个独占实参（L0135）与缺少
      `&`（L0122）；SSA verifier 拒绝同一 loan、共享 loan、已结束 loan 与同一数组的两个独占 loan。
- [x] 数据报矩阵（单文件／项目，`net_udp_datagram::the_datagram_matrix_holds_on_both_entries`）：非空数组收空报文
      （count 0、未截断、数组不变）、短于数组（后缀哨兵不变）、恰好 N（不是截断）、N+1 截断（count N、
      truncated）后下一报文完整、来源等于发送方 `localAddr()`、空数组返回 `InvalidInput` 且下一次非空接收仍得到
      原报文。（Linux）
- [x] 发送边界（单文件／项目）：65507 字节整报收发；65508 字节为 `InvalidInput`（`datagram too large`，endpoint
      为目标），对端随后收到的第一个报文是标记报文；零长度报文到达宿主 socket。（Linux）
- [x] 目标校验（单文件／项目）：目标端口 0 为 `InvalidInput` 且不调用宿主（strace 无 sendto）；IPv4 socket 发往
      `[::1]` 为 `InvalidInput`（getsockname 前置，strace 无 sendto）；未连接 socket 发往已关闭端口返回 Ok。（Linux）
- [x] 与宿主互通：Koven 发往宿主 socket 的字节与零长度报文逐字节到达；宿主发往 Koven 的 6 字节报文进 4 字节
      数组得 `4 true`，`source` 端口等于宿主 socket 端口。（Linux）
- [x] 新原语的类型破坏有 verifier 单测（`open-int-result`、`send-int-high`、`send-exclusive-bytes`、
      `send-int-result`、`receive-shared-buffer`、`receive-shared-raw`、`receive-same-loan`、`receive-int-result`）。
- [x] Linux ASan／LSan：6 个程序 × 单文件／项目导出 IR，均无报告（§10）。
- [x] 受控故障（`native_cli net_udp_faults`，6 例，Linux；LD_PRELOAD 垫片只包装 `sendto`／`recvmsg`，`nm -D` 无
      `recvfrom`；每例单文件／项目两个入口）：短发送（宿主只接受 7 或 0 字节）为 `Other`，宿主只调用一次、不补发，
      对端收到的就是那 7／0 字节报文；`sendto` EINTR 1 次与连续 3 次后重试，整报到达一次；ENOBUFS、ENETUNREACH 为
      `Other`，EMSGSIZE 为 `InvalidInput`（`datagram too large`），EAFNOSUPPORT 为 `InvalidInput`，EACCES 为
      `PermissionDenied`，均不重试；`recvmsg` 失败（ECONNREFUSED 走公共表为 `ConnectionRefused`，EIO 为 `Other`）时
      8 元素哨兵数组逐元素不变、报文仍在队列；`recvmsg` EINTR 1／3 次后重试取得原报文；宿主取走报文后伪造来源：
      非零 scope 的 IPv6 与 `AF_UNIX` 族为 `Unsupported`，来源长度 2 为 `Other`，计数超过数组长度为 `Other`——四者
      数组前缀均已被该报文覆盖、报文丢失（下一次接收得到后一个报文），与 §3.3 一致；scope 0 的伪造 IPv6 来源照常
      解码为 `[::1]:9`（对照）。
- [x] macOS：`net_udp_datagram` 5 例全过，含零长度 `sendto`、未连接发往关闭端口与 65507 字节上限（默认发送缓冲下曾得 EMSGSIZE，设 `SO_SNDBUF` 后通过；CI run 49721839084）。
- [x] IPv6：`[::1]` 双向收发、`[::]` 绑定收不到 IPv4 报文（v6-only）、v6 socket 发往 IPv4 为 `InvalidInput`（CI run 49707600173，macOS 与 Ubuntu）。测试为
      `net_udp_ipv6::udp_sockets_exchange_datagrams_over_ipv6_loopback_on_both_entries` 与
      `net_udp_ipv6::a_v6_only_wildcard_socket_never_receives_ipv4_datagrams`；每个先跑 IPv4 正对照（本机通过），再过宿主 `[::1]` 门禁。
- [x] `borrow_result_kernel_kani` 签名证明扩到 44 个原语（标签 41–43 为 NET2；合入 main 后 39–40 为 SPEC-0974 的 Pow）：CI run 49729637289 `F6 Kani (lang-frontend rest)` VERIFICATION SUCCESSFUL（ac8fd83c4，workflow_dispatch）。
- [x] macOS 独立泄漏证据（CI run 49732498986 `Targeted Tests (macos-15)` 通过，96982a0c7）：`native_cli net_udp_leaks` 在 macOS 上把 sanitizer 导出的 6 个程序
      （程序文本移到共用夹具 `crates/lang-codegen/tests/fixtures/net_udp_programs.rs`）× 单文件／项目各先直接运行、
      再在 `/usr/bin/leaks --atExit` 下运行，要求恰一行汇总 `0 leaks for 0 total leaked bytes` 且退出 0；`leaks`
      缺失、无法检查进程或超时以 `environment blocked:` 失败；发现泄漏时以 `MallocStackLogging=1` 重跑附栈。切分
      与判定逻辑在 `native_cli/macos_leaks.rs`（取自 SPEC-0971 未合入的 `net_stream_leaks`，供以后共用），其
      自检在所有平台运行。

## 6. 技术方案与边界

- frontend：`register_net_names` 追加三个隐藏符号；`StandardPrimitiveKind` 新增 `NetUdpOpen`、`NetSendTo`、
  `NetReceiveFrom`，授权只认 `primitive_sources.net`；`exclusive_operand` 改为按原语匹配下标。
- codegen：`NetCall` 追加三个形态；refine 在 `scalar_text.rs` 的标量原语 build 中接入（地址标量读出为值，
  token 与数组以 loan 交付）；verifier 的操作合同与所有权效果同步；渲染名移到 `NetCall::render_name`
  （`render.rs` 行数不增）。兼容路径不接。
- runtime：系统调用只在 `runtime/net.rs` 及其子模块（新增 `runtime/net/datagram.rs`）声明与调用，按 Z3 不开放
  用户 FFI；捕获主错误后再清理。
- std：`koven/net/net.ko` 的 `netSendDatagram`／`netReceiveDatagram` 只借用 token、不持有资源（同
  `netReadInto` 形状），不插值 Display 值。

## 7. 实施计划

1. [x] 第 1 步：`UdpSocket` 类型、`bind`／`localAddr`／`close`、`netUdpOpen`、`koven.net.udp_open` → 验证：
   `native_cli net_udp`、`net_frontend_types`、`net_datagram_operation_tests`
2. [x] 第 2 步前置：双独占借用探针 → 结论见 §3.2
3. [x] 第 2 步：`Datagram`、`sendTo`／`receiveFrom`、`netSendTo`／`netReceiveFrom`、`koven.net.send_to`／
   `receive_from` → 验证：`native_cli net_udp_datagram`、sanitizer 导出
4. [x] 两宿主证据（macOS、IPv6、Kani）→ 验证：CI run 49721839084、49729637289、49732498986
5. [x] 第 3 步：错误分类两宿主证据、同步 Architecture、Guide 启用 → Guide v0.93（[启用账本](../../archive/migrations/v0.93-enablement.md)），
   Architecture 见 `docs/architecture/ssa-codegen-runtime.md`

## 8. 提交计划

| 顺序 | 提交边界 | 建议提交信息 |
|---|---|---|
| 1 | Spec 与第 1、2 步实现、测试 | `feat(net): NET2 同步未连接 UDP：UdpSocket、sendTo、receiveFrom (SPEC-0992)` |
| 2 | CI 证据回填与 Guide 启用 | `docs: Guide v0.93 启用 NET2 同步未连接 UDP (SPEC-0992)` |

## 9. 未决问题

- ~~Guide 版本号与启用~~：已于 v0.93 启用（2026-12-16 用户「启用并合入」）；Guide 13 已改开头「不定义 UDP」一句、
  网络表与 `endpoint` 一句（加入 sendTo），Guide 15 新增 v0.93 启用边界。
- 地址族不一致的判断用每次发送一次 getsockname（§3.3）；若以后要省掉这次系统调用，需先在两宿主取证
  IPv6 socket 发往 IPv4 的 errno。
- 候选稿 §3 只把「非零 IPv6 scope → `Unsupported`」列为 Err 时数组可能已被覆盖的唯一例外；实现（§3.3）在宿主已取走
  报文后还有三种 Err：来源族不是 IPv4/IPv6（`Unsupported`）、来源地址长度不足（`Other`）、计数超过请求长度
  （`Other`），受控故障证实这三种同样覆盖数组前缀并丢失报文。后两种只在宿主违约时出现。已解决：Guide v0.93 的「数据报接收」
  把例外写为宿主已取走报文后结果无法交付的四种情况（两种 Unsupported、两种仅宿主违约时出现的 Other）。

### 已知边界（依赖其他 Spec，不是 NET2 缺陷）

以下形状在真实 UDP 写法中编不过（候选稿 §5.3 已在 `389c4a5f8` 复测）。`net_udp`／`net_udp_datagram` 只覆盖
已支持的形状。

| 形状 | 归属 | 说明 |
|---|---|---|
| 同一函数持有两个 socket，按条件提前关闭其一 | SPEC-0943（C1） | 对照：两个 socket 都无条件 close 时通过 |
| 同一 unit 有条件关闭时，另一函数插值 Display 值（如 `"${d.source}"`） | SPEC-0943（C1） | 插值标量字段（`"${d.source.port}"`）通过 |
| `if (r is Ok) { val s = r.success … } else { … }` 移出 socket | SPEC-0935（A2） | `when` 写法通过 |
| `when (r)` 消费 socket 后还有语句 | SPEC-0935（A2） | — |
| 条件关闭前后夹普通 `val` | SPEC-0943（C1） | 预期失败，未单独复测 UDP 版 |

本次实测另见两个与 UDP 无关的已有边界（用户 value class 同样复现）：`when (r) { is Ok -> "${r.success.count}" … }`
（窄化后 Result 成功值的字段插值）与 `r.error.endpoint == addr`（可空值类与非空值比较）报 `UnsupportedNode`；
测试改用 `val at = error.endpoint; if (at == null) …` 的辅助函数。

## 10. 验证记录

本机：Linux 6.18 x86_64，无 IPv6；分支基于 main `a30ce2af4`。

| 验收项 / 命令（目标与过滤器） | 结果（实际测试数） | 未运行原因 / 复用证据 |
|---|---|---|
| `cargo test -p lang-cli --test native_cli net_udp` | 11 passed（`net_udp` 6、`net_udp_datagram` 5）；`net_udp_ipv6` 2 例 IPv4 正对照通过后在宿主门禁处 `environment blocked: bind [::1]:0: Address family not supported by protocol (os error 97)` | Linux x86_64 |
| `cargo test -p lang-frontend --test net_frontend_types` | 10 passed（新增 2） | — |
| `cargo test -p lang-codegen --lib net_` | 10 passed（新增 `net_datagram_operation_tests` 3、sanitizer 导出 1） | — |
| strace：作用域结束关闭 100 轮 × 2 socket | 200 个 `socket(SOCK_DGRAM\|SOCK_CLOEXEC)`、202 次 close（200 + 运行时 2），均返回 0 | 手动；IPv4 无 setsockopt |
| strace：重复 bind、端口 0、族不一致、65508 字节 | EADDRINUSE 后立即 close 未发布描述符；端口 0 与族不一致无 sendto；65508 为 EMSGSIZE | 手动 |
| Linux ASan／LSan | 6 个程序 × 单文件／项目 = 12 例，ASan 与 LSan 均退出 0、stdout 逐字节等于 expected、stderr 为空 | `KOVEN_SANITIZER_NET_UDP_ARTIFACTS=… cargo test -p lang-codegen --lib net_udp_programs` 导出，按 `check_native_sanitizers.py` 的 `check_clean_llvm` 步骤手动编译运行 |
| `cargo test -p lang-frontend --no-fail-fast` | 4590 passed，0 failed，23 ignored | — |
| `cargo test -p lang-codegen --no-fail-fast` | 4152 passed，0 failed，76 ignored | — |
| `cargo test -p lang-cli --no-fail-fast` | 865 passed，9 failed：均为环境失败——`project::tests` 的 2 例 `unreadable_*`（以 root 运行）、`net_ipv6_preflight` 3 例、`net_stream_ipv6` 2 例、`net_udp_ipv6` 2 例（本机无 IPv6，`environment blocked:`） | 提交 `591b730a9` 上运行 |
| `cargo test -p lang-cli --test native_cli net_udp_faults` | 6 passed（受控故障，每例单文件／项目两个入口，共 36 次注入运行） | Linux x86_64，需 `cc`；模块仅在 Linux 编译 |
| `cargo test -p lang-cli --test native_cli net_` | 50 passed，7 failed：均为本机无 IPv6 的 `environment blocked:`（`net_ipv6_preflight` 3、`net_stream_ipv6` 2、`net_udp_ipv6` 2）；含 `net_udp_faults` 6、`net_udp_leaks` 程序集自检 1、`net_stream_faults` 4（垫片编译与运行抽到共用的 `preload_shim`） | 受控故障提交上运行 |
| `cargo test -p lang-cli --test native_cli macos_leaks` | 2 passed（`leaks` 报告切分与判定自检，所有平台） | — |
| `cargo test -p lang-codegen --lib net_udp_programs` | 1 passed（程序移到共用夹具后文本逐字节不变，12 例导出） | 夹具移动不改程序，ASan／LSan 未重跑，沿用上方结果 |
| macOS arm64：`native_cli net_udp_leaks`（`leaks --atExit`，6 程序 × 2 入口） | 通过，0 泄漏 | CI run 49732498986 `Targeted Tests (macos-15)`；`leaks` 无法检查进程时测试以 environment blocked 失败而非通过 |
| `scripts/check_native_sanitizers.py` 自带 python unittest | 未重跑 | 本机已知 9 例 harness 环境失败，与本分支无关 |
| macOS arm64：`native_cli net_udp*` 与 sanitizer 导出 | 14 passed | CI run 49721839084 `Targeted Tests (macos-15)`（bbfdd04db）；此前 run 49707600173 上 65507 字节上限一例得 EMSGSIZE，设 `SO_SNDBUF = 65535` 后通过 |
| Ubuntu 26.04：`native_cli net_udp*` 与 sanitizer 导出 | 14 passed | 同一 run；该 run 另有 `single_unit_cli` 的 `fresh_conditional_resource_retires_each_iteration_before_its_actual_backedge` 失败，main 253ed33be 的 push 与定时 CI 同样失败，与本分支无关 |
| IPv6 `net_udp_ipv6` | 2 passed（macOS、Ubuntu CI） | 本机无 IPv6 报 environment blocked；CI run 49707600173 |
| Kani `verify_text_primitive_signatures_exhaustive` | VERIFICATION SUCCESSFUL | CI run 49729637289 `F6 Kani (lang-frontend rest)`；同一 run 的 F6 Lean 与其余 Kani 任务均通过 |
| 合入 main `8eb73269e`（`4c4f72f55`） | 仅 `docs/archive/specs/dependency-graph-full.svg` 冲突，以 `scripts/gen_spec_dag.py` 重新生成；`borrow_result_kernel_kani` 标签表未变（main 未新增原语，NET2 仍为 41–43） | — |
| Guide v0.93 启用：`python3 scripts/check_docs.py`、`git diff --check` | 通过（2247 个 Markdown 文件） | v0.92 快照反向还原后与 main `8eb73269e` 的 `docs/guide/` 逐页原字节一致，摘要见启用账本 |
| `python3 -m unittest discover -s scripts/tests` | 1288 例，9 failed、1 skipped：均为 `test_u0_sanitizer_harness` 的本机缺 clang 18 sanitizer 运行库 | 环境失败，与本分支无关 |
| `python3 scripts/check_rust_sizes.py --base origin/main` | 通过 | — |
| `cargo fmt --all -- --check`；`cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --all-targets -- -D warnings` | 通过 | 合入与启用后 |
| `cargo test -p lang-frontend --no-fail-fast` | 4608 passed，0 failed，23 ignored | 合入与启用后 |
| `cargo test -p lang-codegen --no-fail-fast` | 4154 passed，0 failed，76 ignored | 合入与启用后 |
| `cargo test -p lang-cli --no-fail-fast` | 894 passed，9 failed：同上 9 例环境失败（`unreadable_*` 2、`net_ipv6_preflight` 3、`net_stream_ipv6` 2、`net_udp_ipv6` 2）；`single_unit_cli` 的 `fresh_conditional_resource_retires_each_iteration_before_its_actual_backedge` 本机通过 | 合入与启用后 |

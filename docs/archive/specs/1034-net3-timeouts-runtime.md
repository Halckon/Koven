# SPEC-1034：NET3 socket 超时运行时

> **性质**：交付合同和验收账本 · **状态**：done · **读取时机**：维护 `netDeadline` 与五个带时限的 NET 原语、`koven.net.*_timed` runtime helper、监听器非阻塞等待循环、`net.ko` 的 `netTimed*` 私有入口、七个带 `timeout: Duration` 的公开重载与 `NetErrorKind.TimedOut` 时 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | `KOV-P5-NET3` |
| 所属 Phase | 2–5 |
| 语言规范 | 现行 [Guide 13 网络 owner 与 koven.net](../../guide/13-program-runtime-standard-library.md#网络-owner-与-kovennet)（v0.97 启用公开超时重载与 `TimedOut`，见 [v0.97 启用账本](../migrations/v0.97-enablement.md)；v0.94 启用同批的 SPEC-1031／1032／1033 时超时只有运行时）；候选稿为项目文件 `koven/proposals/2026-12-16-net3-timeouts-draft.md` §2、§3、§5（审阅基线 main `26e4e1904`，Guide v0.93）。本 Spec 交付候选稿 §5.5 第 1 步（运行时、隐藏原语与私有入口）与第 3 步（七个公开重载与 `TimedOut`，见 §3.4；Guide 13／15 于 v0.97 启用） |
| 批准依据 | 用户 2026-12-16 21:08 SGT「按建议来」：采用候选稿 §6 全部推荐。本 Spec 实施决定 3（非正时长立即超时、不调用宿主）、决定 5（connect／accept／read／write／writeAll／receiveFrom 六个操作）、决定 6 的运行时部分（内部状态 -11 只表示调用方时限到期，宿主 ETIMEDOUT 仍归 Other）与决定 7 (a)(b)(c)（IO2 例外扩展到 `poll`／`fcntl`／`clock_gettime`；E3 形状不作门禁；扩展属性放行前先做第 0、1 步）。用户 2026-12-18「把剩下的继续做完」：在 `koven.time.Duration`（Guide v0.96，#916）就绪后实施公开步骤——决定 1（A：`Duration`）、决定 4（A：同名重载）、决定 6（A：追加 `TimedOut`，宿主 ETIMEDOUT 仍归 Other）与证据矩阵。用户 2026-12-19 00:04 SGT「按建议启用并合入」：追加 `ConnectedUdpSocket.receive` 的带时限重载，Guide 取下一个空号 v0.97 启用 |
| 前置 Spec | SPEC-0927、SPEC-0971、SPEC-0992、SPEC-1031 |
| 前置 ADR | 无 |
| 关联 ADR | [ADR-0026](../../adr/accepted/0026-linux-x86-64-native-host.md)（Linux x86_64 + glibc 动态链接，平台适配层直接调用宿主接口） |
| 阻塞项 | 无（Guide v0.97）。macOS 上 backlog 满时 connect 不挂起（#921 CI 实测两例均 `skip:`），改用 pf 丢 SYN 的定向步骤后两例在 macOS CI 真正跑到并通过（§9、§10，PR #923 合入 `b8d29a681`）；macOS 运行时与 Kani 证据由 main CI 取得，2026-12-20 回填（§10「CI 证据回填」）；主干 `c073a0695` 复核见 §11 |
| 影响范围 | `lang-frontend`、`lang-codegen`、`lang-std`、`lang-cli`（测试） |
| 语言语义变更 | 是（Guide v0.97）：`koven.net` 新增七个带 `timeout: koven.time.Duration` 的公开重载与 `NetErrorKind.TimedOut`（第十一个 case） |
| 开发分支 | 公开步骤：`feature/spec-1034-timeouts-public`（基于 main `d01aad7a5`，启用前合入 main `dd519fc38`），经 PR #921 合入 main `8d808c73d`；macOS pf 步骤 `feature/spec-1034-macos-connect-stall` 经 PR #923 合入 `b8d29a681`。运行时步骤：`feature/net3-timeouts`（基于集成分支 `feature/net3` `ea5b184b8`）；已与 SPEC-1033 一起合入集成分支 `feature/net3`。合流后带时限的 connect 与 receive 携带 scope：`netTcpConnectTimed` 的端点字同 `netTcpConnect` 为 Long（`scope << 32 | family << 16 | port`，同一 `encode_endpoint` 写 `sin6_scope_id`，`netTimedConnect` 先做与 `TcpStream.connect` 相同的 scope 检查），`netReceiveFromTimed` 用 24 字节来源数组（`[19..23)` scope、`[23]` 截断）并按 `netDecodeAddr` 解码 `V6Scoped`；Kani 标签由 55–60 重排为 50–55；运行时步骤已随 NET3 集成分支经 #913 合入 main（`8b2ae43a5`，Guide v0.94，超时仍只有运行时） |

前置 Spec 链接：[SPEC-0927](0927-net0-socket-owner-adapter.md)（NET0 owner、release token 与适配层）、
[SPEC-0971](0971-net1-tcp-stream.md)（NET1 TCP 流）、[SPEC-0992](0992-net2-udp-datagram.md)（NET2 `receive_from`
双独占借用）、[SPEC-1031](1031-net3-udp-connect-range-write.md)（区间读写 helper 的 `ranged` 变体、已连接 UDP 复用
`receive_from`）。

## 1. Goal

完成后，受信任标准源 `koven/net/net.ko` 拥有六个带时限的私有入口，语义即候选稿 §2、§3（只差公开签名与
`TimedOut` case）：

- `netTimedConnect`、`netTimedAccept`、`netTimedReadInto`、`netTimedWriteOnce`、`netTimedWriteEvery`、
  `netTimedReceiveDatagram`（后者也服务 `ConnectedUdpSocket.receive`），时长为 `Long` 纳秒；
- 一次调用一个单调时钟截止时间，不早于时限返回，EINTR、虚假就绪与 `writeAll` 的中间短写都不重置截止时间；
- 零或负时长立即超时，不读时钟、不创建 socket、不调用 `poll`／`recv`／`send`／`recvmsg`；
- 超时后流、监听器与 socket 照常可用，数组不变，不取走连接、字节或报文；`write` 有进度即 `Ok(n)`。

公开步骤（`koven.time.Duration` 在 Guide v0.96 就绪后）在资源类型上加转调这些入口的七个重载、把 -11 映射到新
case `NetErrorKind.TimedOut`，没有动运行时（§3.4），Guide v0.97 启用：

- `TcpStream.connect(addr, timeout)`（companion）、`TcpListener.accept(timeout)`、`TcpStream.read(&buffer, timeout)`、
  `TcpStream.write(bytes, timeout)`、`TcpStream.writeAll(bytes, timeout)`、`UdpSocket.receiveFrom(&buffer, timeout)`、
  `ConnectedUdpSocket.receive(&buffer, timeout)`，`timeout: koven.time.Duration`，以 `timeout.inWholeNanoseconds` 转调；
- `TimedOut` 只表示调用方时限到期，描述文本「timed out」，`operation` 与 `endpoint` 同无时限接口。

## 2. 背景

候选稿 §0：公开超时接口以 `koven.time.Duration` 表示时长，而 `Duration` 的构造入口（`Int.seconds` 等）与
`inWholeX` 都是扩展属性；扩展属性的表面语法门禁（`docs/proposals/v1-undefined-surfaces.md` §3.1 可信扩展声明
基底、§4.1 `koven.time`、§10.3 复评）2026-12-14 未放行，2026-12-15 用户裁定 `koven.time` 整体推迟且不以函数
形式替代。共识稿 §4 允许整数时长只用于内部原型。所以本 Spec 按候选稿 §5.5 先做第 1 步：运行时、隐藏原语与
`Long` 纳秒私有入口，不发布任何公开重载。第 0 步（同名重载探针）已在 SPEC-1031 期间通过。

## 3. 范围与需求

### 3.1 隐藏原语

只在授权标准源可解析（用户源命名报 L0080，`import koven.net.*` 不带出）：

| 原语 | 签名 | 借用 |
|---|---|---|
| `netDeadline(timeoutNanos: Long): Long` | 读 `CLOCK_MONOTONIC`，饱和加法；负时长按 0；时钟失败返回 -6 | 无 |
| `netTcpConnectTimed(high: Long, low: Long, familyPort: Long, deadline: Long): Long` | 同 `netTcpConnect` 加绝对截止时间（端点字自 SPEC-1033 合流起为 Long，携带 scope）；返回描述符或负状态码 | 无 |
| `netAcceptTimed(handle: NetHandle, deadline: Long): Long` | 返回新描述符或负状态码 | 共享借用 token |
| `netReadTimed(handle, inout buffer: Array<UByte>, start: Int, end: Int, deadline: Long): Long` | 区间形态（同 `netReadRange`） | token 共享，数组独占（下标 1） |
| `netWriteTimed(handle, bytes: Array<UByte>, start: Int, end: Int, deadline: Long): Long` | 区间形态（同 `netWriteRange`） | token 与数组共享 |
| `netReceiveFromTimed(handle, inout buffer, inout raw, deadline: Long): Long` | 同 `netReceiveFrom` | token 共享，两个数组独占且互不相同（下标 1、2） |

读写取区间形态，`writeAll` 循环与以后公开的区间超时重载都不需要新原语。

### 3.2 运行时

- 截止时间之后的每次等待：`now ≥ deadline` 即返回 -11（不调用 `poll`）；否则剩余纳秒向上取整为毫秒、单次截到
  `INT_MAX`，`poll` 返回 0 或 EINTR 都回到循环重读时钟；就绪后以 `MSG_DONTWAIT` 做一次 `recv`／`send`／`recvmsg`
  （Linux 发送仍带 `MSG_NOSIGNAL`），EAGAIN／EWOULDBLOCK／EINTR 视为虚假就绪回到等待。POLLHUP／POLLERR 不单独
  解释，交给随后的系统调用按现有分类报告。
- 带时限的 send 另在那一次 `send` 前后用 `fcntl`（`F_GETFL`／`F_SETFL`）临时打开 `O_NONBLOCK`，在成功、
  EAGAIN／EINTR 回到等待与其他失败三条路径上都恢复读到的原标志（先按 send 的 errno 分类，再恢复）；两宿主同一路径。
  原因：XNU 的 `sendit` 把 flags 原样交给 `sosend`，`sosendcheck` 只在 `SS_NBIO`（`O_NONBLOCK`）或内核私有的
  `MSG_NBIO` 时返回 EWOULDBLOCK，`MSG_DONTWAIT` 只用于 `sblock`；阻塞流上的 `sosend` 循环到 `resid` 为 0，所以
  `poll` 报可写（低水位）后一次大 `send` 会一直等到全部入队，对端不读即永久阻塞（macOS CI 实测挂死，见 §10）。
  接收侧 `soreceive` 遵守 `MSG_DONTWAIT`（与 `MSG_NBIO`、`SS_NBIO` 并列），`recv`／`recvmsg` 不改；accept 在已非阻塞
  的监听器上，connect 自己管理 `O_NONBLOCK`，都不受影响。恢复标志失败（只可能是并发关闭造成的 EBADF）时描述符
  状态未知，按 `fcntl` 的 errno 报告失败。
- connect：先检查截止时间（到期即 -11，不创建 socket）；Linux `SOCK_NONBLOCK`、macOS `fcntl` 创建非阻塞描述符；
  EINPROGRESS／EINTR 后等 POLLOUT，读 `SO_ERROR`，0 为成功并清除 `O_NONBLOCK` 后发布，非 0 按现有错误表分类；
  超时或失败都在运行时内关闭描述符。
- 监听器：`define_open` 的监听分支在 listen 后设 `O_NONBLOCK`。无时限 accept 改为不带截止时间的同一等待循环
  （`poll(-1)`），公开合同不变；就绪后 accept 得 EINTR／EAGAIN（连接已被对端重置或取走）时回到等待，其他 errno 按现有表分类。macOS 上 accept
  得到的描述符继承 `O_NONBLOCK`，在已有的流配置之后清除；Linux 不继承。
- 内部状态码 -11 = TimedOut。宿主报告的 ETIMEDOUT 仍按现有表归 Other。
- 系统接口只在 `llvm/runtime/net.rs` 及其子模块：新增 `runtime/net/deadline.rs`（`poll`、`clock_gettime`、
  `getsockopt` 声明，等待循环、截止时间、`O_NONBLOCK` 切换与 `SO_ERROR` 读取）；`fcntl` 声明从仅 macOS 改为两宿主。

### 3.3 标准源私有入口

`net.ko` 末尾的私有函数只借用 token、不持有资源（同 `netReadInto`）。空数组规则先于时限检查：TCP 空读、空写返回
`Ok(0)`／`Ok(Unit)`，空接收数组为 `InvalidInput`「receive buffer is empty」，都不读时钟。`netTimedDeadline` 对非正
时长直接给 -11。`operation` 与无时限接口相同，`endpoint` 规则不变（connect 为请求地址，其余为 null）。

`netStatusError` 把 -11 映射为 `NetError(TimedOut, operation, endpoint, "timed out")`（候选稿 §4）。运行时步骤
期间（公开重载之前）这里曾暂归 Other，公开步骤只改了 kind。

### 3.4 公开重载（候选稿 §1.2、§6 决定 1、4、6）

- `net.ko` 顶部 `import koven.time.Duration`。标准源之间的 import 与用户源相同：CLI 把 `koven/time/time.ko` 作为
  常驻标准源加入每个 unit（`standard_sources.rs`），`time.ko` 自身又 import `koven.math`；登记次序（math、net、
  time）不影响解析，不需要新的授权种类，net 源也不获得时间原语。
- 七个重载与无时限接口同名、末位多一个 `timeout: Duration`（重载探针见候选稿 §6 附注），每个都是一行转调
  （`timeout.inWholeNanoseconds` → 私有入口的纳秒参数），所以非正时长、空数组先于时限、`operation`、`endpoint`
  等规则全部沿用 §3.3。
- `NetErrorKind` 末尾追加 `TimedOut`，既有 case 的序号不变；Guide 13 已要求穷尽 `when` 保留 `else`。
- `ConnectedUdpSocket.receive(&buffer, timeout)` 候选稿未列，用户 2026-12-19 按建议追加，与 `receiveFrom` 共用
  `netTimedReceiveDatagram`（`operation` 为 `ConnectedUdpSocket.receive`）。
- 不公开：区间读写的超时重载、`TcpStream.connectHost` 与 `sendTo`／`send` 的超时（§4）。

## 4. 非目标

`koven.time.Duration` 本身（L6b，Guide v0.96）；`sendTo`／`send` 的超时（决定 5）；
`TcpStream.connectHost` 的超时（候选稿未定义：可由标准源在解析结果上复用 `netTcpConnectTimed` 并共用一个截止时间，
不需要新原语，留作公开步骤的后续项）；区间读写的公开超时重载（原语已是区间形态）；取消、异步、socket 级默认超时；
挂起期间的计时语义；Windows。其中区间读写、`connectHost` 与 `sendTo`／`send` 的超时已由
[SPEC-1044](1044-net3-remaining-timeouts.md) 补齐（Guide v0.98）。

## 5. 验收标准

- [x] 前端：用户源命名六个超时原语报 L0080；截止时间必须是 Long；读与接收缺 `&` 报 L0122；接收的两个数组不能相同；
      原始描述符不能代替 token；关闭后的 token 不能再借（L0131）（`net_frontend_types` 新增 2 例）。
- [x] SSA verifier：六个新形态的标量类型、loan 种类、两数组同一、结果类型破坏与已结束 loan 均被拒绝，渲染确定
      （`net_timed_operation_tests` 3 例）。
- [x] runtime 层原生测试（Linux；C 驱动定义 `poll`／`recv`／`send`／`recvmsg`／`socket`／`clock_gettime` 钩子后转给宿主）：
      截止时间饱和、负值按 0；监听器是非阻塞的、无时限 accept 在虚假就绪（accept 得 EAGAIN）后仍阻塞到连接到达；accept／read／receive_from 超时
      不早返回、不取走连接／字节／报文、数组不变；注入 EINTR 与虚假就绪（`poll` 报可读但 `recv` 得 EAGAIN）后总耗时
      仍约等于时限且每次 `poll` 参数按剩余时间递减；超过 24.8 天的截止时间使 `poll` 参数截到 `INT_MAX`；write 有进度
      即返回计数、缓冲区满后无进度超时，宿主 `send` 都在 `O_NONBLOCK` 下发出（驱动的 `send` 钩子核对），注入的
      EAGAIN 与 ECONNRESET 之后描述符恢复阻塞；connect 成功发布阻塞描述符、被拒为 ConnectionRefused、backlog 填满的监听器
      上超时并关闭描述符（`llvm::runtime::net::deadline::tests` 6 例）。
- [x] 标准源层原生测试（Linux）：测试专用 `net.ko` 变体（原文加上转调私有入口的测试成员）经生产 Unit 路径导出 IR，
      与计数垫片链接运行：超时报告的 operation、超时后数组为哨兵、流与 socket 照常可用、writeAll 共用截止时间超时、
      空数组规则先于时限、已连接 UDP 共用接收入口、总耗时不少于各时限之和；非正时长不读时钟、socket 只有 4 个、
      `poll` 只有无时限 accept 的 1 次、无 `recv`／`send`／`recvmsg`（`native_sanitizer_tests::conformance::net_timed` 2 例）。
- [x] 现有 NET 原生测试在非阻塞监听器下通过（`native_cli net_` IPv4 74 例，见 §10）。
- [x] Kani `verify_text_primitive_signatures_exhaustive` 扩到 56 个原语（集成分支上标签 50–55 为本 Spec，`tag < 56`；
      SPEC-1033 不新增标签）：main `8b2ae43a5`（运行时步骤随 PR #913 合入）上 `F6 Kani (lang-frontend rest: 178 harnesses)`
      该证明 VERIFICATION SUCCESSFUL，178／178（run 50123017409，job 154549910676）。
- [x] macOS arm64：runtime 层测试（connect 超时一例在非 Linux 上跳过，见 §9）、accept 描述符清除继承的 `O_NONBLOCK`、
      connect 被拒时 revents 与 `SO_ERROR`、`fcntl` 两宿主声明：CI 49993000826 上 7 例通过，带时限 write 的 2 例
      （`timed_write_reports_progress_then_times_out_without_progress`、`net_timed_private_entries_time_out_and_keep_state`）
      因 XNU 的 send 不理会 `MSG_DONTWAIT` 而挂死；已按 §3.2 改为临时 `O_NONBLOCK`：macOS CI 运行 50012923921（`619a56f6c`）9 项超时测试全部通过。
      合入后复验：main `8b2ae43a5` 的 `Targeted Tests (macos-15)`（run 50176867538，job 154740410280）`runtime::net::deadline::tests`
      7 例、`conformance::net_timed` 2 例与 `net_timed_operation_tests` 3 例全部通过。
- [x] 公开重载端到端（Linux，`native_cli net_timeout`，单文件与项目两个入口，程序集在
      `lang-codegen/tests/fixtures/net_timeout_programs.rs`）：accept 超时不取走连接、之后的连接照常 accept；read 超时
      数组不变、之后按序读到数据；connect／write／writeAll 带时限在活的对端上照常完成；32 MiB `write` 部分进度且对端
      恰好收到这 n 字节；对端不读时 `writeAll` 超时、对端收到 pattern 的前缀；receiveFrom 超时数组不变、之后的报文
      照常收到；零与负时长对六个重载都立即 `TimedOut` 且不调用宿主（已排队的连接、数据、报文都还在，write 没有字节
      到达对端）；空数组规则先于时限；`operation` 同无时限接口；程序用 `markNow()` 核对不早返回（与运行时同为
      `CLOCK_MONOTONIC`）。connect 对 backlog 填满的回环监听器（测试进程以 `listen(fd, 0)` 和非阻塞客户端制造，同
      `timed_driver.c`）300 ms 超时、Display 为 `TcpStream.connect 127.0.0.1:<port>: timed out`，并在
      `RLIMIT_NOFILE = 32` 下连做 100 轮 10 ms 超时全部 `TimedOut`；设了 `KOVEN_STALLED_CONNECT_PORT` 时改连宿主防火墙丢
      SYN 的该端口、探测不挂起即失败（macOS CI 用 pf）；两者都没有时非 Linux 宿主打印 `skip:`。共 6 例。
      启用时追加 `ConnectedUdpSocket.receive` 一例（两入口）：超时数组不变、非对端来源的报文不结束等待、负时长不取走
      已排队的对端报文、之后照常收到且 `source` 为对端、空数组 InvalidInput 先于时限。共 7 例。
- [x] 公开重载 Linux ASan／LSan：sanitizer 导出（`conformance::net_timeout`）6 程序 × 单文件／项目 = 12 例（启用前 5 程序 10 例），按
      `check_native_sanitizers.py` 的 `check_clean_llvm` 手动编译运行，ASan 与 LSan 均退出 0、stdout 逐字节等于期望、
      stderr 为空（CI 的 `--linux` 不含 net 程序集，同 SPEC-1031）。
- [x] connect 超时恰好关闭一次（手动 strace，见 §10）。
- [x] macOS arm64：`native_cli net_timeout` 两入口与 `net_timeout_leaks`（`leaks --atExit` 6 程序 × 2 入口 0 泄漏）：#921 CI 通过；connect 超时两例在该 CI 上均为 `skip:`（§10）。
- [x] macOS arm64 connect 超时真正跑到：定向步骤「Connect timeout stall via pf (SPEC-1034, macOS)」以 pf 丢弃发往回环端口
      47391 的 SYN 并设 `KOVEN_STALLED_CONNECT_PORT`，两例不挂起即失败：开发分支 `feature/spec-1034-macos-connect-stall`
      的 CI 两例通过且未跳过（§10）。
- [x] 防挂死：两个测试入口以 60 秒看门狗运行子进程（`test_support::output_within`，超时杀掉子进程并带已收集的
      输出失败），C 驱动与垫片另设 `alarm(90)` 兜底，测试进程被外部杀掉时不留孤儿进程。

## 6. 技术方案与边界

- frontend：`register_net_names` 追加六个隐藏符号；`StandardPrimitiveKind` 新增 `NetDeadline`、`NetTcpConnectTimed`、
  `NetAcceptTimed`、`NetReadTimed`、`NetWriteTimed`、`NetReceiveFromTimed`，授权只认 `primitive_sources.net`；
  `exclusive_operand` 记 `NetReadTimed` 下标 1、`NetReceiveFromTimed` 下标 1 与 2。
- codegen：`NetCall` 追加 `Deadline`、`TcpConnectTimed`、`AcceptTimed`、`ReadTimed`、`WriteTimed`、`ReceiveFromTimed`；
  refine 在 `scalar_text.rs` 接入；verifier 合同同各自的无时限形态再加一个 Long 截止时间；adapter 把截止时间以 i64
  交给 helper。兼容路径不接。
- runtime：`define_read`／`define_write` 的 `(ranged, timed)`、`define_receive_from`／`define_tcp_connect`／`define_accept`
  的 `timed` 参数生成带时限变体，无时限变体除监听器与 accept 外 IR 形状不变；alloca 只在入口块。
- std：私有入口与测试成员的形状见 §3.3；E3 五类形状不影响标准源（只借用 token，connect 超时的关闭在运行时内）。

## 7. 实施计划

1. [x] 前端原语、SSA 形态、refine、verifier、adapter → 验证：`net_frontend_types`、`net_timed_operation_tests`
2. [x] runtime：`deadline.rs`、带时限 helper、非阻塞监听器 → 验证：`runtime::net::deadline::tests`、`native_cli net_`
3. [x] `net.ko` 私有入口与 -11 映射 → 验证：`conformance::net_timed`
4. [x] 两宿主证据（macOS、Kani）→ main `8b2ae43a5` CI（§10「CI 证据回填」）
5. [x] 公开步骤的标准源部分：七个重载、`TimedOut`、证据矩阵（§3.4、§5）→ 验证：`native_cli net_timeout`、
   `conformance::net_timeout`、手动 strace／ASan／LSan
6. [x] Guide 13／15 启用（§9 第 4 项）→ Guide v0.97，`python3 scripts/check_docs.py`

## 8. 提交计划

| 顺序 | 提交边界 | 建议提交信息 |
|---|---|---|
| 1 | 原语、SSA、runtime、私有入口与测试 | `feat(net): NET3 socket 超时运行时与私有入口 (SPEC-1034)` |
| 2 | Spec 与索引 | `docs(spec): SPEC-1034 NET3 socket 超时运行时` |
| 3 | 公开重载、`TimedOut`、标准源镜像与证据 | `feat(net): NET3 公开超时重载与 NetErrorKind.TimedOut (SPEC-1034)` |
| 4 | Spec 与架构文档 | `docs(spec): SPEC-1034 公开超时接口实现与验收记录` |

## 9. 未决问题与已知边界

**公开步骤**（`koven.time.Duration` 已随 #916 在 Guide v0.96 启用；2026-12-18 在 `feature/spec-1034-timeouts-public` 实施）：

1. [x] `net.ko` 六个公开重载（候选稿 §1.2），以 `timeout.inWholeNanoseconds` 转调 `netTimed*`（§3.4）；启用时按用户
   2026-12-19 的决定追加第七个 `ConnectedUdpSocket.receive(&buffer, timeout)`。区间读写的超时重载、`connectHost` 与
   `sendTo`／`send` 的超时不公开（候选稿未列，以后按需另行提出）。
2. [x] `NetErrorKind.TimedOut` 第十一个 case，`netStatusError` 的 -11 分支改用它。Guide 13「系统超时等未归类的宿主错误
   为 Other」一句的补充区分随第 4 项。
3. [x] 公开表面的证据矩阵（候选稿 §5.4）：`native_cli net_timeout` 端到端（单文件／项目）、strace 核对 connect 超时
   恰好 close 一次、`RLIMIT_NOFILE = 32` 下 100 轮 connect 超时不泄漏（committed 测试与手动 `ulimit` 各一次）、
   `writeAll` 超时后对端收到前缀、Linux ASan／LSan 程序集（启用时 6 程序 12 例）；macOS `leaks`（`net_timeout_leaks`）
   与两入口测试待启用分支的 CI。
4. [x] Guide 13 改开头「不定义……超时」一句、网络表（三行七个重载）、新增「超时」两段（候选稿 §2、§3）与错误段落
   （TimedOut 与宿主超时的区分，候选稿 §4）；Guide 15 新增 v0.97 启用边界；启用时 main `dd519fc38` 为 v0.96，取下一个
   空号 v0.97（打开中的 #919、#920 不改 Guide 版本），冻结 v0.96 快照并登记 [v0.97 启用账本](../migrations/v0.97-enablement.md)。

其他边界：

- 测试入口：用户源无法命名隐藏原语；公开重载之后用户程序经 `Duration` 走到超时路径（`native_cli net_timeout`）。
  标准源层测试仍用测试专用的 `net.ko` 变体直接以纳秒驱动私有入口（含已连接 UDP 的接收；只在 `lang-codegen` 测试内
  生成，不进入 `lang-std` 与 CLI）。
- 标准源镜像：`net.ko` import `koven.time` 后，所有自行装配含 net 的 unit 的地方都要带上 `time.ko` 与 `math.ko`：
  `lang-codegen` sanitizer 导出（`conformance.rs` 的 `ExportKind::Net`／`NetFixture` 改为 math、net、time 三份并按 CLI
  授权）、`scripts/release_probe_sanitizers.py` 的标准输入登记（z42／z44 两个 net 探针的导出多出 `math.ko`、
  `time.ko`）。`scripts/loan_kernel/phase2_replay/tests/host/standard.rs` 的 CLI 标准源副本早已含 `time.ko`，无需改动；
  `net_frontend_types` 用最小 net 夹具，不受影响。
- connect 超时的 runtime 测试与 `native_cli net_timeout` 的 connect 超时一例都依赖 Linux 在 backlog 填满时丢弃 SYN；
  非 Linux 上这两例造不出挂起时打印 `skip:` 并通过。CI 只在测试失败时显示捕获的输出，macOS CI 通过
  不能说明是否跳过；启用时加的 macOS 定向步骤以 `--exact --show-output` 单独再跑这两例，#921 的 CI 日志显示两例都是
  `skip:`（macOS 的 backlog 填满不挂起 connect）。因此两例与 C 驱动都接受 `KOVEN_STALLED_CONNECT_PORT`：设了就改连该
  回环端口，先以非阻塞 connect 探测 300 ms 内不连上也不被拒绝，否则失败而不是跳过。macOS 定向步骤改为「Connect
  timeout stall via pf (SPEC-1034, macOS)」：`sudo pfctl -E` 取引用令牌，载入只含
  `block drop quick on lo0 proto tcp from any to 127.0.0.1 port 47391` 的规则集后跑两例，退出时恢复
  `/etc/pf.conf` 并释放令牌。Targeted Tests 的常规运行不设该变量，macOS 上仍打印 `skip:`。
- 单调时钟：两宿主都用 `CLOCK_MONOTONIC`（macOS 计入休眠），合同不定义挂起语义，不违反候选稿 §2。
- 时钟读取失败（实际不会发生）返回 -6（Other「network operation failed」）。
- 超时后关闭描述符失败不改变 -11 结果（描述符已不发布）。
- 带时限 send 的 `O_NONBLOCK` 切换作用于打开文件描述（open file description），不是单个描述符：切换窗口内，经
  `dup`／继承共享同一文件描述的其他描述符（例如另一线程或子进程）上的阻塞调用会看到非阻塞语义。NET 的 owner 模型
  只有一个持有者、不提供 `dup`，所以语言内不可观察；公开步骤若引入共享或 fd 导出需重新评估。每次带时限 send 多
  三次 `fcntl`（`F_GETFL` 与两次 `F_SETFL`），无时限路径不变。

## 10. 验证记录

本机：Linux 6.18 x86_64，无 IPv6；分支基于 `feature/net3` `ea5b184b8`。

| 验收项 / 命令（目标与过滤器） | 结果（实际测试数） | 未运行原因 / 复用证据 |
|---|---|---|
| `cargo test -p lang-codegen --lib runtime::net::deadline` | 6 passed | Linux x86_64；需 `cc` |
| `cargo test -p lang-codegen --lib --no-fail-fast` | 4168 passed，0 failed，76 ignored（新增 `net_timed_operation_tests` 3、`conformance::net_timed` 2、`runtime::net::deadline::tests` 6；既有 net sanitizer 导出与 SSA 测试照常通过） | — |
| `cargo test -p lang-cli --tests --no-fail-fast` | 918 passed，11 failed：`kovenc` bins 的 2 例 `project::tests` `unreadable_*`（以 root 运行）与 `native_cli` 的 9 例本机无 IPv6 的 `environment blocked:`（`net_ipv6_preflight` 3、`net_stream_ipv6` 2、`net_udp_ipv6` 2、`net_udp_connected_ipv6` 2），均为既有环境失败；`native_cli` 580 passed，其中 `net_` IPv4 测试 74 例在非阻塞监听器下全部通过 | Linux x86_64 |
| `cargo test -p lang-frontend --test net_frontend_types` | 16 passed（新增 2） | — |
| `cargo test -p lang-frontend --lib` | 1275 passed，0 failed，15 ignored（含 `borrow_result_kernel` 的原语集合与签名表） | — |
| Kani `verify_text_primitive_signatures_exhaustive`（集成后标签 50–55） | 未运行 | 本机无 `cargo kani`；待 CI（F6 Kani） |
| macOS arm64（CI 49993000826，`feature/net3` `669559824`） | 带时限 runtime／标准源测试 9 例中 7 例通过；`timed_write_reports_progress_then_times_out_without_progress` 与 `net_timed_private_entries_time_out_and_keep_state` 挂死约 60 分钟后取消（孤儿进程 `timed`、`net-timed`） | 原因见 §3.2（XNU `sosend` 不理会 `MSG_DONTWAIT`）；同一驱动的 `poll`／`recv` 钩子在 macOS 上生效（读侧虚假就绪一例通过），排除钩子问题 |
| macOS arm64（修复后） | Targeted Tests (macos-15) 通过：9 项超时测试全过，lang-codegen lib 4255、native_cli 575 全过 | CI 运行 50012923921，`619a56f6c` |
| macOS 修复后本机复验（Linux x86_64）：`cargo test -p lang-codegen --lib --no-fail-fast` | 4169 passed，0 failed，76 ignored；`runtime::net::deadline` 7 例与 `conformance::net_timed` 2 例全过。临时撤掉 `O_NONBLOCK` 切换时 write 例由 `send` 钩子报 `timed=1 blocking=1` 失败；临时加一个 `pause()` 的模式时看门狗在 60 秒杀掉子进程并失败（两处临时改动均已撤回） | Linux 上 `MSG_DONTWAIT` 本身生效，钩子核对把 macOS 的合同带到 Linux |
| `cargo test -p lang-cli --test native_cli net_ --no-fail-fast` | 81 passed，10 failed，均为本机无 IPv6／无 link-local 的既有环境失败（`net_ipv6_preflight` 3、`net_stream_ipv6` 2、`net_udp_ipv6` 2、`net_udp_connected_ipv6` 2、`net_scope_ipv6` 1） | Linux x86_64 |
| `cargo fmt --all -- --check`、`cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --all-targets -- -D warnings`、`python3 scripts/check_docs.py`、`python3 scripts/check_rust_sizes.py --base origin/main` | 通过 | — |

### 公开步骤（2026-12-18，`feature/spec-1034-timeouts-public`，基于 main `d01aad7a5`）

本机：Linux 6.18 x86_64，以 root 运行，无 IPv6；LLVM 21（`/opt/llvm21`）。

| 验收项 / 命令（目标与过滤器） | 结果（实际测试数） | 未运行原因 / 复用证据 |
|---|---|---|
| `cargo test --locked -p lang-cli --test native_cli net_timeout` | 7 passed（新增 `net_timeout` 6 例：accept、read、write／writeAll 前缀、非正时长、receiveFrom 各走两个入口，connect 超时两入口 × `RLIMIT_NOFILE = 32`；`net_timeout_leaks` 程序集自检 1 例） | Linux x86_64；connect 超时一例在 Linux 上不允许 `skip:` |
| `cargo test --locked -p lang-cli --test native_cli net_ --no-fail-fast` | 90 passed，9 failed，1 ignored；9 例均为本机无 IPv6 的既有 `environment blocked:`（`net_ipv6_preflight` 3、`net_stream_ipv6` 2、`net_udp_ipv6` 2、`net_udp_connected_ipv6` 2） | — |
| `cargo test --locked -p lang-cli --tests --no-fail-fast` | 1010 passed，11 failed，1 ignored：`kovenc` bins 的 2 例 `project::tests` `unreadable_*`（以 root 运行）与 `native_cli` 的上述 9 例 IPv6，均为既有环境失败 | — |
| `cargo test --locked -p lang-codegen --lib --no-fail-fast` | 4201 passed，0 failed，76 ignored（`conformance::net_timed` 2 例改为期望 `TimedOut`；新增 `conformance::net_timeout` 导出 1 例；net sanitizer 导出改为 math、net、time 三份标准源后 z42／z44 与各 net 程序集照常通过） | — |
| `cargo test --locked -p lang-codegen --lib net` | 32 passed | — |
| Linux ASan／LSan：`KOVEN_SANITIZER_NET_TIMEOUT_ARTIFACTS=… cargo test -p lang-codegen --lib net_timeout_programs` 导出后按 `check_native_sanitizers.py` 的 `check_clean_llvm` 手动编译运行 | 10／10：5 程序 × 单文件／项目，ASan 与 LSan 均退出 0、stdout 逐字节等于 expected、stderr 为空 | CI 的 `--linux` 不含 net 程序集（同 SPEC-1031） |
| 手动 `strace -f -e trace=socket,connect,close,poll` 跑 connect 超时程序（backlog 填满的回环监听器，1 次 300 ms + 100 次 10 ms） | 101 次 `socket(AF_INET, SOCK_STREAM\|SOCK_CLOEXEC\|SOCK_NONBLOCK)`、101 次 `connect` 得 EINPROGRESS、101 次 `poll`、每个描述符恰好 `close` 一次，0 次 EBADF，无遗留描述符 | 监听器由临时 Python 脚本以 `listen(0)` 与非阻塞客户端制造，不入仓 |
| 手动 `ulimit -n 32` 与 `prlimit --nofile=32:32` 跑同一程序 | 两次都输出 `100`（100 轮全部 `TimedOut`），无 EMFILE，退出 0；首轮 Display 为 `TcpStream.connect 127.0.0.1:<port>: timed out`，耗时不少于 300 ms | 同一断言也在 `native_cli net_timeout` 中常驻 |
| `cargo test --locked -p lang-frontend --test net_frontend_types` | 17 passed | 最小 net 夹具，不依赖真实 `net.ko` |
| `cargo test --locked -p lang-std` | 1 passed | — |
| `cd scripts/loan_kernel/phase2_replay && cargo test --locked --offline` | 559 passed，0 failed（55 个测试二进制；CLI 标准源副本已含 `time.ko`，未改） | — |
| `cd scripts/loan_kernel/rust && cargo test --locked --offline` | 124 passed，0 failed | — |
| `python3 -m pytest scripts/tests -k 'not u0'` | 1273 passed，1 skipped，32 deselected | — |
| `python3 scripts/conformance_gate.py --baseline conformance/baseline-aef3f4f8.tsv` | probes 198／199（1 例 known_unimplemented），programs 13／13，regression 0 | — |
| `python3 scripts/check_api_examples.py --cli target/debug/kovenc` | 通过 | — |
| `cargo fmt --all -- --check`、`cargo clippy --locked -p lang-frontend -p lang-codegen -p lang-cli --all-targets -- -D warnings`、`python3 scripts/check_docs.py`、`python3 scripts/check_rust_sizes.py --base origin/main`、`python3 scripts/gen_spec_dag.py`（无变化） | 通过 | — |
| macOS arm64：`native_cli net_timeout`（connect 超时是否 `skip:`）、`net_timeout_leaks`（`leaks --atExit`） | 未运行 | **待 macOS CI** |
| Kani `verify_text_primitive_signatures_exhaustive` | 未运行（公开步骤不新增原语） | 本机无 `cargo kani`；待 CI |

### 启用（2026-12-19，Guide v0.97，合入 main `dd519fc38` 后）

本机同上。新增 `ConnectedUdpSocket.receive` 带时限重载与第 6 个程序 `timeout_connected_receive`。

| 验收项 / 命令（目标与过滤器） | 结果（实际测试数） | 未运行原因 / 复用证据 |
|---|---|---|
| `cargo test --locked -p lang-cli --test native_cli net_timeout` | 8 passed（`net_timeout` 7 例两入口，含新增已连接 UDP 一例；程序集自检 1 例） | Linux x86_64 |
| `cargo test --locked -p lang-cli --test native_cli net_ --no-fail-fast` | 91 passed，9 failed，1 ignored；9 例均为本机无 IPv6 的既有 `environment blocked:`（同上表） | — |
| `cargo test --locked -p lang-codegen --lib net` | 32 passed | — |
| Linux ASan／LSan（导出 `conformance::net_timeout` 后按 `check_clean_llvm` 手动编译运行） | 12／12：6 程序 × 单文件／项目，ASan 与 LSan 均退出 0、stdout 逐字节等于 expected、stderr 为空 | CI 的 `--linux` 不含 net 程序集 |
| `cargo test --locked -p lang-frontend --test net_frontend_types`、`-p lang-std`、`--test guide_litmus` | 17、1、23 passed | — |
| `phase2_replay`、`loan_kernel/rust`（`--offline`） | 559、124 passed，0 failed | — |
| `python3 -m pytest scripts/tests -k 'not u0'` | 1273 passed，1 skipped，32 deselected | — |
| `conformance_gate.py --baseline conformance/baseline-aef3f4f8.tsv`、`check_api_examples.py --cli target/debug/kovenc`、`check_tutorial.py` | probes 198／199（1 例 known_unimplemented），programs 13／13，regression 0；通过；43 例执行 | — |
| `cargo fmt --all -- --check`、`cargo clippy --locked -p lang-frontend -p lang-codegen -p lang-cli --all-targets -- -D warnings`、`check_docs.py`、`check_rust_sizes.py --base origin/main`、`gen_spec_dag.py` | 通过 | — |
| macOS：`net_timeout`／`net_timeout_leaks`（6 程序）与 connect 超时是否 `skip:`（CI 步骤「Connect timeout stall visibility (SPEC-1034, macOS)」的 `--show-output`） | 未运行 | **待 CI** |

### macOS connect 挂起（2026-12-19，`feature/spec-1034-macos-connect-stall`，基于 main `8d808c73d`）

#921 CI（run 50340999037，macOS Targeted Tests 作业 155294739109）的定向步骤日志：`native_cli` 一例打印
`skip: a full backlog does not stall connect on this host`，`deadline` 一例打印 `connect-timeout: skip: …`，即 macOS 上
connect 超时此前未真正跑到。本分支加 `KOVEN_STALLED_CONNECT_PORT` 与 pf 步骤（§9）。

| 验收项 / 命令（目标与过滤器） | 结果（实际测试数） | 未运行原因 / 复用证据 |
|---|---|---|
| 不设变量：`cargo test --locked -p lang-cli --test native_cli net_timeout::connect_timeout -- --show-output`、`cargo test --locked -p lang-codegen --features loan-observation-test-support --lib llvm::runtime::net::deadline::tests::timed_connect_publishes -- --show-output` | 1、1 passed（Linux backlog 路径，未打印 `skip:`） | Linux x86_64 |
| `iptables -I INPUT -i lo -p tcp --dport 47391 --tcp-flags SYN,ACK,RST SYN -j DROP` 后设 `KOVEN_STALLED_CONNECT_PORT=47391` 跑同两例 | 1、1 passed；`native_cli` 打印 `stalled connect via KOVEN_STALLED_CONNECT_PORT=47391` | 本机以 iptables 代替 pf 验证变量路径 |
| 删去规则、保留变量再跑同两例 | 两例均失败：`KOVEN_STALLED_CONNECT_PORT=47391 does not stall connect`（不再跳过） | 负向对照 |
| macOS：定向步骤「Connect timeout stall via pf (SPEC-1034, macOS)」（workflow_dispatch run 50353805929，Targeted Tests (macos-15) 作业 155339503322，头 `5bb6caf56`） | `pfctl -s rules` 显示 `block drop quick on lo0 inet proto tcp from any to 127.0.0.1 port = 47391`；`native_cli` 一例 1 passed，打印 `stalled connect via KOVEN_STALLED_CONNECT_PORT=47391`，耗时 6.78 s（#921 跳过时 0.00 s）；`deadline` 一例 1 passed，未打印 `skip:`（设变量时不挂起即失败）；退出时恢复 `/etc/pf.conf`、`pf disabled`。整轮 19 作业成功、1 个按条件跳过 | — |

### CI 证据回填（2026-12-20，文档收尾）

只读 GitHub Actions 记录，不改代码；作业日志按测试名逐条核对。上文「待 macOS CI」「待 CI」各行由此关闭。

| 验收项 / 命令（目标与过滤器） | 结果（实际测试数） | 未运行原因 / 复用证据 |
|---|---|---|
| main `8b2ae43a5`（运行时步骤随 PR #913 合入）`F6 Kani (lang-frontend rest: 178 harnesses)` | `verify_text_primitive_signatures_exhaustive` VERIFICATION SUCCESSFUL（`tag < 56`，标签 50–55 为本 Spec）；178／178 | run 50123017409，job 154549910676，2026-12-17 |
| main `8b2ae43a5` `Targeted Tests (macos-15)` | `llvm::runtime::net::deadline::tests` 7 passed、`conformance::net_timed` 2 passed、`ssa::net_timed_operation_tests` 3 passed | run 50176867538，job 154740410280，2026-12-17 |
| main `8d808c73d`（PR #921 合入，Guide v0.97）`Targeted Tests (macos-15)`／`(ubuntu-26.04)` | 均成功；macOS 上 `net_timeout` 7 例两入口与 `net_timeout_leaks`（`leaks --atExit`）2 例通过 | run 50405012764，job 155517807762／155517807778，2026-12-18 |
| PR #923 头 `5850ee138`（pf 步骤）`Targeted Tests (macos-15)` | 成功；PR 合入 main `b8d29a681` | job 155557775946，2026-12-19 |
| 后续复验：PR #930 头 `81b81476a` `Targeted Tests (macos-15)` | `deadline::tests` 8 例（含 SPEC-1044 的 UDP 发送一例）、`net_timeout` 12 例、`net_timeout_leaks`、pf 步骤（打印 `stalled connect via KOVEN_STALLED_CONNECT_PORT=47391`）全部通过 | run 50562388973，job 156016486124，2026-12-20 |
## 11. 主干双宿主复核

复核 [主干 CI 50457319380 attempt 1](https://github.com/Halckon/Koven/actions/runs/50457319380/attempts/1) 的 `c073a0695` 实际测试日志。
[macOS arm64](https://github.com/Halckon/Koven/actions/runs/50457319380/job/155689690725) 与 [Linux x86_64](https://github.com/Halckon/Koven/actions/runs/50457319380/job/155689690827) 的 `timed_write_reports_progress_then_times_out_without_progress`、
`net_timed_private_entries_time_out_and_keep_state` 均通过。公开 `net_timeout::` 测试在 macOS
通过 11 项、Linux 通过 10 项。实际挂起的独立证据沿用 §10 的 pf 与 Linux 记录。

[F6 Kani 50457319326](https://github.com/Halckon/Koven/actions/runs/50457319326/job/155688718411) 在同一提交核验了 `verify_text_primitive_signatures_exhaustive`（标签 0–60，展开界 9），该作业 178 项全部通过。

# SPEC-1034：NET3 socket 超时运行时

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护 `netDeadline` 与五个带时限的 NET 原语、`koven.net.*_timed` runtime helper、监听器非阻塞等待循环、`net.ko` 的 `netTimed*` 私有入口，或准备 NET3 公开超时接口时 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-P5-NET3` |
| 所属 Phase | 2–5 |
| 语言规范 | 现行 [Guide 13 网络 owner 与 koven.net](../../guide/13-program-runtime-standard-library.md#网络-owner-与-kovennet)（v0.94，仍不定义超时；同版启用的 SPEC-1031／1032／1033 见 [v0.94 启用账本](../../archive/migrations/v0.94-enablement.md)）；候选稿为项目文件 `koven/proposals/2026-12-16-net3-timeouts-draft.md` §2、§3、§5（审阅基线 main `26e4e1904`，Guide v0.93）。**无公开表面**：本 Spec 只交付候选稿 §5.5 第 1 步（运行时、隐藏原语与私有入口），Guide 与用户可见接口不变 |
| 批准依据 | 用户 2026-12-16 21:08 SGT「按建议来」：采用候选稿 §6 全部推荐。本 Spec 实施决定 3（非正时长立即超时、不调用宿主）、决定 5（connect／accept／read／write／writeAll／receiveFrom 六个操作）、决定 6 的运行时部分（内部状态 -11 只表示调用方时限到期，宿主 ETIMEDOUT 仍归 Other）与决定 7 (a)(b)(c)（IO2 例外扩展到 `poll`／`fcntl`／`clock_gettime`；E3 形状不作门禁；扩展属性放行前先做第 0、1 步）。决定 1、2、4 与 `TimedOut` case 属于公开步骤，不在本 Spec |
| 前置 Spec | SPEC-0927、SPEC-0971、SPEC-0992、SPEC-1031 |
| 前置 ADR | 无 |
| 关联 ADR | [ADR-0026](../../adr/accepted/0026-linux-x86-64-native-host.md)（Linux x86_64 + glibc 动态链接，平台适配层直接调用宿主接口） |
| 阻塞项 | 公开接口被扩展属性门禁阻塞（见 §9）；macOS 带时限 write 挂死已修复（§3.2），待 CI 重跑；macOS 证据（accept 清除继承的 `O_NONBLOCK`、connect 被拒时的 revents 与 `SO_ERROR`、backlog 满时是否丢 SYN）与 Kani 待 CI |
| 影响范围 | `lang-frontend`、`lang-codegen`、`lang-std` |
| 语言语义变更 | 否（隐藏原语与私有函数；公开接口与 Guide 启用是后续步骤） |
| 开发分支 | `feature/net3-timeouts`（基于集成分支 `feature/net3` `ea5b184b8`，尚未开 PR）；已与 SPEC-1033 一起合入集成分支 `feature/net3`。合流后带时限的 connect 与 receive 携带 scope：`netTcpConnectTimed` 的端点字同 `netTcpConnect` 为 Long（`scope << 32 | family << 16 | port`，同一 `encode_endpoint` 写 `sin6_scope_id`，`netTimedConnect` 先做与 `TcpStream.connect` 相同的 scope 检查），`netReceiveFromTimed` 用 24 字节来源数组（`[19..23)` scope、`[23]` 截断）并按 `netDecodeAddr` 解码 `V6Scoped`；Kani 标签由 55–60 重排为 50–55 |

前置 Spec 链接：[SPEC-0927](0927-net0-socket-owner-adapter.md)（NET0 owner、release token 与适配层）、
[SPEC-0971](../../archive/specs/0971-net1-tcp-stream.md)（NET1 TCP 流）、[SPEC-0992](../../archive/specs/0992-net2-udp-datagram.md)（NET2 `receive_from`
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

公开步骤（`koven.time.Duration` 就绪后）只需在资源类型上加转调这些入口的重载、把 -11 映射到新 case，不再动运行时。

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

**`TimedOut` 不公开。** 候选稿 §5.5 把 `NetErrorKind.TimedOut` 列在第 3 步「`net.ko` 公开重载与 `TimedOut`」，
且在没有公开超时接口时它对用户不可达。本 Spec 只让 `netStatusError` 把 -11 映射为
`NetError(Other, operation, endpoint, "timed out")`；描述文本与候选稿 §4 一致，公开步骤只改 kind。

## 4. 非目标

公开超时重载与 `koven.time.Duration`；`NetErrorKind.TimedOut`；Guide 13／15 改动；`sendTo`／`send` 的超时（决定 5）；
`TcpStream.connectHost` 的超时（候选稿未定义：可由标准源在解析结果上复用 `netTcpConnectTimed` 并共用一个截止时间，
不需要新原语，留作公开步骤的后续项）；区间读写的公开超时重载（原语已是区间形态）；取消、异步、socket 级默认超时；
挂起期间的计时语义；Windows。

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
- [ ] Kani `verify_text_primitive_signatures_exhaustive` 扩到 56 个原语（集成分支上标签 50–55 为本 Spec，`tag < 56`；
      SPEC-1033 不新增标签）：待 CI（F6 Kani）。
- [ ] macOS arm64：runtime 层测试（connect 超时一例在非 Linux 上跳过，见 §9）、accept 描述符清除继承的 `O_NONBLOCK`、
      connect 被拒时 revents 与 `SO_ERROR`、`fcntl` 两宿主声明：CI 49993000826 上 7 例通过，带时限 write 的 2 例
      （`timed_write_reports_progress_then_times_out_without_progress`、`net_timed_private_entries_time_out_and_keep_state`）
      因 XNU 的 send 不理会 `MSG_DONTWAIT` 而挂死；已按 §3.2 改为临时 `O_NONBLOCK`：macOS CI 运行 50012923921（`619a56f6c`）9 项超时测试全部通过。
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
4. [ ] 两宿主证据（macOS、Kani）→ 待 CI
5. [ ] 公开步骤（见 §9）

## 8. 提交计划

| 顺序 | 提交边界 | 建议提交信息 |
|---|---|---|
| 1 | 原语、SSA、runtime、私有入口与测试 | `feat(net): NET3 socket 超时运行时与私有入口 (SPEC-1034)` |
| 2 | Spec 与索引 | `docs(spec): SPEC-1034 NET3 socket 超时运行时` |

## 9. 未决问题与已知边界

**公开步骤还缺什么**（扩展属性放行、`koven.time.Duration` 最小子集按候选稿 §1.1 单独启用之后）：

1. `net.ko` 六个公开重载（候选稿 §1.2）：`TcpStream.connect(addr, timeout)`、`TcpListener.accept(timeout)`、
   `TcpStream.read(&buffer, timeout)`／`write(bytes, timeout)`／`writeAll(bytes, timeout)`、
   `UdpSocket.receiveFrom(&buffer, timeout)`，各自以 `timeout.inWholeNanoseconds`（或 `Duration` 的私有纳秒字段）
   转调 `netTimed*`；`ConnectedUdpSocket.receive(&buffer, timeout)` 与区间超时重载是否一并公开由用户决定（候选稿未列）。
2. `NetErrorKind.TimedOut` 第十个 case，`netStatusError` 的 -11 分支改用它；Guide 13「系统超时等未归类的宿主错误为
   Other」一句补充区分。
3. 公开表面的证据矩阵（候选稿 §5.4）：`native_cli` 端到端（单文件／项目）、strace 核对 connect 超时恰好 close 一次、
   低 `RLIMIT_NOFILE` 下 100 轮 connect 超时不泄漏、`writeAll` 超时后对端收到前缀、Linux ASan／LSan 程序集、macOS
   `leaks`。本 Spec 的 runtime 与标准源层测试覆盖语义，不替代这些。
4. Guide 13 改开头「不定义……超时」一句、网络表、错误段落；Guide 15 新增启用边界；版本号取 main 的下一个空号。

其他边界：

- 测试入口：用户源无法命名隐藏原语，也没有公开重载，所以没有原生用户程序能走到超时路径；本 Spec 不加用户可见的
  后门，标准源层测试用测试专用的 `net.ko` 变体（只在 `lang-codegen` 测试内生成，不进入 `lang-std` 与 CLI）。公开前的
  `native_cli` 证据因此只能覆盖无时限路径（监听器非阻塞后的 accept）。
- connect 超时的 runtime 测试依赖 Linux 在 backlog 填满时丢弃 SYN；macOS 是否同样丢弃待 CI，非 Linux 上该例打印
  `skip:` 并通过，公开步骤需要在 macOS 上另找制造挂起的办法（候选稿 §5.4）。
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

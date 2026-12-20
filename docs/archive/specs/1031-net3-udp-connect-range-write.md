# SPEC-1031：NET3 已连接 UDP 与区间读写

> **性质**：交付合同和验收账本 · **状态**：done · **读取时机**：维护 `ConnectedUdpSocket`、`TcpStream`／`UdpSocket` 的区间重载、NET3 socket 原语或其平台适配时 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | `KOV-P5-NET3` |
| 所属 Phase | 2–5 |
| 语言规范 | 现行 [Guide 13 网络 owner 与 koven.net](../../guide/13-program-runtime-standard-library.md#网络-owner-与-kovennet)（v0.94 启用 `ConnectedUdpSocket` 与区间读写，见 [v0.94 启用账本](../migrations/v0.94-enablement.md)）；候选稿为项目文件 `koven/proposals/2026-12-16-net3-udp-range-scope-draft.md` §A、§B、§4、§5（审阅基线 main `26e4e1904`，Guide v0.93） |
| 批准依据 | 用户 2026-12-16 21:08 SGT「按建议来」：采用候选稿 §6 全部推荐（见候选稿 §6 题注）。本 Spec 只实施 A（已连接 UDP，决定 1–3）与 B（区间读写，决定 4–6）及决定 10 的 (a)(b)(c)(d)；C（带 scope 的 IPv6，决定 7–9）另开分支，不在本 Spec |
| 前置 Spec | SPEC-0927、SPEC-0971、SPEC-0992 |
| 前置 ADR | 无 |
| 关联 ADR | [ADR-0045](../../adr/accepted/0045-thread-entry-contract.md)（内建资源类型与平台策略的先例，经 SPEC-0927 沿用） |
| 阻塞项 | 无（Guide v0.94；macOS、IPv6 与 Kani 证据由 PR #913 合入后 main `8b2ae43a5` 的 CI 取得，2026-12-20 回填，见 §10「CI 证据回填」）；主干 `c073a0695` 复核见 §11 |
| 影响范围 | `lang-frontend`、`lang-codegen`、`lang-cli`、`lang-std` |
| 语言语义变更 | 是（Guide v0.94） |
| 开发分支 | `feature/net3-udp-connect-range`（A、B 实现与测试）；集成分支 `feature/net3`（与 SPEC-1032 本地合流验证），经 PR #913 合入 main `8b2ae43a5` |

前置 Spec 链接：[SPEC-0927](0927-net0-socket-owner-adapter.md)（NET0 owner、release token 与适配层）、
[SPEC-0971](0971-net1-tcp-stream.md)（NET1 TCP 流、`koven.net.write` 的偏移）、
[SPEC-0992](0992-net2-udp-datagram.md)（NET2 `UdpSocket`、`Datagram`、`receive_from` 双独占借用）。

## 1. Goal

完成后，`import koven.net.*` 的程序可以在 Linux x86_64 与 macOS arm64 上：

- 用半开区间 `[start, end)` 重载读写 TCP 流与发送 UDP 数据报（`TcpStream.write`／`writeAll`／`read`、
  `UdpSocket.sendTo`、`ConnectedUdpSocket.send`），越界一律为 `InvalidInput`「invalid byte range」且不调用宿主；
- 用 `ConnectedUdpSocket.connect(peer)` 一步创建已连接 UDP socket，`send`／`receive` 与对端交换数据报，
  得到对端拒绝时的 `ConnectionRefused` 提示，显式 `close()` 或在作用域结束时自动关闭；宿主 close 恰好一次。

## 2. 背景

NET0–NET2 已在 Guide v0.79／v0.87／v0.93 启用。NET2 的回环探针为了「收多少转发多少」不得不复制数组前缀，
Guide 13 也写明「本版不公开偏移或范围重载」；已连接 UDP 在 NET2 草案附录只有草图。候选稿 §0 把 NET3 拆成
三项独立扩展，按 B → A → C 交付；本 Spec 覆盖 B 与 A。

NET3 不新增语法与诊断码、不追加 `NetErrorKind` case：沿用普通 Unit → SSA Refine、单一 `Operation::Net`
与授权标准源 `koven/net/net.ko`，只追加隐藏原语、runtime helper 与公开 Koven 源码表面。成员重载的前提已由
候选稿 §6 的最小探针核对（同一 value class 的成员、companion 函数与带 `inout` 的成员都能按参数个数重载）。

## 3. 范围与需求

### 3.1 B：区间读写

- **公开表面**（`net.ko`，以同名重载加在原接口旁，原接口不变）：
  - `TcpStream.write(bytes: Array<UByte>, start: Int, end: Int): Result<Int, NetError>`：只发送
    `bytes[start, end)`，返回本次交给宿主的字节数 `1 ≤ n ≤ end - start`（从 `start` 算起）。
  - `TcpStream.writeAll(bytes: Array<UByte>, start: Int, end: Int): Result<Unit, NetError>`：以 `start + sent`
    为偏移循环到区间末尾；Err 时的前缀规则同 `writeAll`。
  - `TcpStream.read(inout buffer: Array<UByte>, start: Int, end: Int): Result<Int, NetError>`：只写
    `buffer[start, start + n)`，区间外元素不变；非空区间上 `Ok(0)` 为有序 EOF。
  - `UdpSocket.sendTo(bytes: Array<UByte>, start: Int, end: Int, addr: SocketAddr): Result<Unit, NetError>`：
    `bytes[start, end)` 作为一个数据报，其余同 `sendTo`。
  - `ConnectedUdpSocket.send(bytes: Array<UByte>, start: Int, end: Int): Result<Unit, NetError>`（§3.2）。
- **边界检查先于一切**：`0 ≤ start ≤ end ≤ size` 不成立时返回 `InvalidInput`（描述 `invalid byte range`），
  operation 同原接口；`sendTo` 区间版的检查先于目标端口 0 与地址族检查，`endpoint` 为目标地址，其余为 null。
  不调用宿主，不读写数组。共用私有 `netRangeValid`／`netRangeError`。
- **空区间**：TCP `write` 返回 `Ok(0)`、`writeAll` 返回 `Ok(Unit)`、`read` 返回 `Ok(0)`，都不调用宿主；UDP
  空区间发出零长度数据报。借用模式与原接口相同；不承诺零复制或无分配。**不提供 UDP 接收区间**。
- **隐藏原语**（`text_primitive.rs` 签名，SSA 为同名 `NetCall`）：
  - `netWriteRange(handle: NetHandle, bytes: Array<UByte>, start: Int, end: Int): Long`（token 与数组 Shared）；
  - `netReadRange(handle: NetHandle, inout buffer: Array<UByte>, start: Int, end: Int): Long`（数组 Exclusive）；
  - `netSendToRange(handle, bytes, start: Int, end: Int, high: Long, low: Long, familyPort: Int): Long`：第一个 7 形参
    原语，`borrow_result_kernel_kani` 形参上界 5 → 7、展开界 6 → 8。
- **runtime helper**：`koven.net.write_range`／`read_range`（`runtime/net/io.rs`，与 `write`／`read` 同一生成函数）、
  `koven.net.send_to_range`（`runtime/net/datagram.rs`，与 `send_to` 同一生成函数）。三者先由共用的 `check_range`
  按数组真实长度复查 `0 ≤ start ≤ end ≤ length`（越界返回 InvalidInput，纵深防御，同 NET1 的偏移检查），再对
  `data[start, end)` 执行原 helper 的规则。

### 3.2 A：`ConnectedUdpSocket`

- **公开表面**（`net.ko`）：
  - `ConnectedUdpSocket`：只持有私有 `NetHandle` 字段的 value class，与 `UdpSocket` 同为 MoveOnly 资源，复用同一
    drop glue 与 `netClose`；用户不能构造、解构或命名 token。与 `UdpSocket` 之间没有转换。
  - `ConnectedUdpSocket.connect(peer: SocketAddr): Result<ConnectedUdpSocket, NetError>`（companion）：对端端口 0 在
    `net.ko` 内返回 `InvalidInput`（描述 `peer port is 0`），不调用宿主。失败的 operation 为
    `ConnectedUdpSocket.connect`，`endpoint` 为 `peer`。
  - `send(bytes)`／`send(bytes, start, end)`：`Result<Unit, NetError>`；整数组形态以 `[0, size)` 调用同一 helper。
  - `receive(inout buffer: Array<UByte>): Result<Datagram, NetError>`：复用 NET2 的 `netReceiveDatagram`
    （截断、空报文、空数组 `InvalidInput`「receive buffer is empty」、Err 时数组不变与来源不可表示的例外均同
    `receiveFrom`），`source` 由同一次 `recvmsg` 得到，恒为对端。
  - `peerAddr()`／`localAddr()`：`Result<SocketAddr, NetError>`；`close()`：`own` 接收者。
  - 其余操作的 `endpoint` 为 null；operation 依次为 `ConnectedUdpSocket.send`、`.receive`、`.peerAddr`、
    `.localAddr`、`.close`。`netReadPeerAddr` 与 `netReceiveDatagram` 改为接收 `own operation: String`。
- **不可达报告**：ICMP 端口不可达在宿主上挂起，之后某一次 `send` 或 `receive` 返回 `ECONNREFUSED`，走公共表为
  `ConnectionRefused`；至多一次、不对应特定报文、不取走数据报，socket 仍可用；阻塞中的 `receive` 被唤醒。宿主
  不保证报告。
- **无超时**（决定 10(c)）：对端不回复且宿主未报拒绝时 `receive` 永远阻塞；IO2 例外扩展到 `udp_connect`、已连接发送、
  区间读写与区间发送，边界同 NET0–NET2（决定 10(b)）。
- **隐藏原语**：
  - `netUdpConnect(high: Long, low: Long, familyPort: Int): Long`，编码与返回同 `netUdpOpen`；
  - `netSend(handle: NetHandle, bytes: Array<UByte>, start: Int, end: Int): Long`（token 与数组 Shared）。
  - 接收复用 `netReceiveFrom`，对端查询复用 `netPeerAddr`。
- **runtime helper**：
  - `i64 koven.net.udp_connect(i64 high, i64 low, i32 family_port)`：`define_open` 的第三种 `SocketKind`，与
    `udp_open` 相同（Linux `SOCK_DGRAM | SOCK_CLOEXEC`；macOS 事后 `FD_CLOEXEC` 并设 `SO_SNDBUF = 65535`；IPv6
    设 `IPV6_V6ONLY = 1`；不设 `SO_REUSEADDR`），只把 bind 换成一次 connect；EINTR 同其他失败：先取 errno，
    再关闭未发布描述符并返回 Err，不重连。
  - `i64 koven.net.send(i64 fd, ptr data, i64 length, i32 start, i32 end)`（`runtime/net/connected.rs`）：区间复查后
    一次 `send`，只在 EINTR 时重试；空区间传有效非空指针发零长度报文；计数等于区间长度为成功，其他非负计数为
    Other（不补发）；EMSGSIZE → 内部状态 -10（`net.ko` 归 InvalidInput「datagram too large」），其余同公共表。
    Linux 带 `MSG_NOSIGNAL`；macOS 不设标志、不设 `SO_NOSIGPIPE`（UDP 没有 SIGPIPE 路径，同 NET2）。

## 4. 非目标

C 部分（`IpAddr.V6Scoped`、带 scope 的 IPv6 输入输出）；已连接 UDP 的断开（`connect(AF_UNSPEC)`）、改连与
「先 bind 后 connect」或指定本地端点的形状；UDP 接收区间；组播、广播、对端为未指定／IPv4-mapped 地址的结果；
`IP_RECVERR` 等扩展错误队列；超时、deadline、非阻塞、取消；批量收发；DNS；跨线程转移 socket；Windows；
修复 §9 所列条件资源形状边界。

## 5. 验收标准

B（区间读写）：

- [x] 前端：用户源命名 `netWriteRange`／`netReadRange`／`netSendToRange`／`netUdpConnect`／`netSend` 报 L0080；区间读
      缺 `&` 报 L0122；关闭后的 token 不能再借给区间原语（L0131）；原始描述符不能代替 token
      （`net_frontend_types` 新增 2 例）。
- [x] SSA verifier：五个新形态的标量类型、loan 种类、结果类型破坏与已结束 loan 均被拒绝
      （`net_range_operation_tests` 3 例）。
- [x] 越界：TCP `write`／`writeAll`／`read` 与 UDP `sendTo` 的三种越界形状（`start < 0`、`start > end`、`end > size`）
      均为 `InvalidInput`「invalid byte range」，数组不变；空区间（含 `size` 处的空区间）返回 `Ok(0)`／`Ok`；`sendTo`
      区间检查先于端口 0，`endpoint` 为目标（`native_cli net_range`，单文件／项目）。
- [x] 不调用宿主：Linux 垫片日志证实 15 个越界调用与 3 个空区间都没有 `send`／`recv`／`sendto`／`recvmsg`，
      唯一的宿主调用是随后的合法写（`net_udp_connected_faults::out_of_bounds_ranges_never_reach_the_host_on_both_entries`）。
- [x] TCP 区间写只发送区间、区间读只写窗口：`write(bytes, 2, 5)` 返回 1..=3，`writeAll` 发送其余，服务端区间读
      凑满 `[2, 9)`，窗口外保持哨兵；`shutdownWrite` 后非空区间读得 `Ok(0)` 且数组不变。
- [x] UDP 区间发送：`[2, 5)` 作为 3 字节报文到达、空区间发零长度报文、整区间 `[0, size)` 与整数组相同；合法区间下
      地址族不一致仍为 `invalid argument`。

A（已连接 UDP）：

- [x] 回显（单文件／项目）：`localAddr` 为 127.0.0.1 与非零端口、`peerAddr` 等于对端；对端看到的来源等于
      `localAddr`；整数组、区间、空数组、空区间各一个报文；回复的 `source` 等于对端。
- [x] `receive` 截断（5 字节进 4 字节数组得 `4 true`，下一报文完整）、空数组 `InvalidInput` 且不取走报文；第三方
      发往客户端端点的报文被宿主丢弃。
- [x] 不可达报告：连接已关闭端口后 `send` 成功，随后阻塞 `receive` 返回 `ConnectionRefused`，数组不变；该端口
      重新绑定后同一 socket 的 `send` 到达（Linux；子进程期限 20 秒）。
- [x] 端口 0 对端为 `InvalidInput`「peer port is 0」，`endpoint` 为请求对端；`main(): Result<Unit, NetError>` 入口以
      `?` 传播时退出码 1、stderr 为 `error: ConnectedUdpSocket.connect 127.0.0.1:0: peer port is 0`。
- [x] 描述符释放：`RLIMIT_NOFILE = 32` 下作用域结束关闭与显式 close 各 200 轮；Linux 上 connect 失败（广播对端
      EACCES，只借它走宿主失败路径）100 轮不留描述符。
- [x] 受控故障（Linux，单文件／项目）：`send` EINTR 1／3 次后整报到达一次；短发送（7／0 字节）为 Other 且不补发；
      ECONNREFUSED → `ConnectionRefused`、EMSGSIZE → `InvalidInput`「datagram too large」、ENOBUFS → Other，均不重试；
      `recvmsg` ECONNREFUSED／EIO 时数组不变、报文仍在队列，EINTR 1／3 次后重试取得原报文。
- [x] Kani `verify_text_primitive_signatures_exhaustive` 扩到 49 个原语（标签 44–48 为 NET3；集成分支 `feature/net3` 与 SPEC-1032 合流后共 50 个，`NetResolve` 为标签 49）：main `8b2ae43a5` 上 `F6 Kani (lang-frontend rest: 178 harnesses)`（run 50123017409，job 154549910676）该证明 VERIFICATION SUCCESSFUL（该提交为 `tag < 56`，含标签 44–49），178／178。
- [x] Linux ASan／LSan：sanitizer 导出 6 个程序 × 单文件／项目（`net_udp_connected_programs`）。
- [x] macOS arm64：`native_cli net_range`、`net_udp_connected*` 通过，含 ICMP 不可达在 `receive` 上报告、已连接 socket 的
      `recvmsg` 填写来源端点、macOS `connect` 路径的 `FD_CLOEXEC` 与 `SO_SNDBUF`：main `8b2ae43a5` 的 `Targeted Tests (macos-15)`
      （run 50176867538，job 154740410280）`net_range` 3、`net_udp_connected` 6（广播 EACCES 一例只在 Linux 编译）全部通过，
      不可达一例未改测试顺序即通过（§9）。
- [x] macOS 独立泄漏证据：`native_cli net_udp_connected_leaks` 在 `leaks --atExit` 下 6 程序 × 2 入口 0 泄漏：同一 job 中
      `net_udp_connected_programs_report_zero_leaks_under_macos_leaks_on_both_entries` 与程序集自检通过。
- [x] IPv6：`[::1]` 上已连接收发、区间 `sendTo` 族不一致、v6 不可达报告（`net_udp_connected_ipv6` 2 例；本机无 IPv6 报
      `environment blocked:`）：同一 run 的 `Targeted Tests (ubuntu-26.04)`（job 154740410476）与 macOS job 均 2 例通过（无 IPv6
      时该测试以 `environment blocked:` 失败，通过即在真实 `[::1]` 上运行）。

## 6. 技术方案与边界

- frontend：`register_net_names` 追加五个隐藏符号；`StandardPrimitiveKind` 新增 `NetWriteRange`、`NetReadRange`、
  `NetSendToRange`、`NetUdpConnect`、`NetSend`，授权只认 `primitive_sources.net`；`exclusive_operand` 把
  `NetReadRange` 的下标 1 记为独占。
- codegen：`NetCall` 追加 `WriteRange`、`ReadRange`、`SendToRange`、`UdpConnect`、`Send`；refine 在
  `scalar_text.rs` 接入（区间端点与地址标量读出为值，token 与数组以 loan 交付）；verifier 的操作合同与所有权效果
  同步；adapter 把区间端点以 i32 交给 helper。兼容路径不接。
- runtime：系统调用只在 `runtime/net.rs` 及其子模块（新增 `runtime/net/connected.rs`）；`define_read`／
  `define_write`／`define_send_to` 加 `ranged` 参数生成区间变体，非区间变体的 IR 形状不变；`define_open` 加
  `SocketKind::ConnectedDatagram`。
- std：`net.ko` 的新私有函数只借用 token、不持有资源（同 `netReadInto`），不插值 Display 值。

## 7. 实施计划

1. [x] B：区间重载、三个区间原语与 helper → 验证：`native_cli net_range`、`net_frontend_types`、`net_range_operation_tests`
2. [x] A：`ConnectedUdpSocket`、`netUdpConnect`／`netSend`、`koven.net.udp_connect`／`send` → 验证：`native_cli net_udp_connected`
3. [x] 受控故障、IPv6 测试、leaks／sanitizer 程序集 → 验证：`net_udp_connected_faults`、sanitizer 导出
4. [x] 两宿主证据（macOS、IPv6、Kani）→ main `8b2ae43a5` CI（§10「CI 证据回填」）
5. [x] Guide 13 启用 → Guide v0.94（[v0.94 启用账本](../../archive/migrations/v0.94-enablement.md)），Guide 15 新增 v0.94 启用边界

## 8. 提交计划

| 顺序 | 提交边界 | 建议提交信息 |
|---|---|---|
| 1 | B 实现与测试 | `feat(net): NET3 TCP/UDP 半开区间读写重载 (SPEC-1031)` |
| 2 | A 实现与测试 | `feat(net): NET3 已连接 UDP ConnectedUdpSocket (SPEC-1031)` |
| 3 | 受控故障、IPv6、leaks 与 sanitizer 程序集 | `test(net): NET3 受控故障、IPv6 与泄漏程序集 (SPEC-1031)` |
| 4 | Spec 与索引 | `docs(spec): SPEC-1031 NET3 已连接 UDP 与区间读写` |

## 9. 未决问题与已知边界

- ~~Guide 启用~~：已于 v0.94 启用（2026-12-18 用户「启用并合入」）；Guide 13 写入候选稿 §A.1、§B.1 的条文（已连接 UDP、
  区间读写），删去「本版不公开偏移或范围重载」一句，ConnectionRefused 的说明扩到已连接 UDP。
- macOS 上 ICMP 不可达的报告位置（下一次 `send` 还是 `receive`）只由 BSD 源码推断；`net_udp_connected` 的不可达
  一例在 macOS 上若改由 `send` 报告，需按 CI 结果调整测试顺序（合同本身允许二者之一）。已解决：macOS CI（§10「CI 证据
  回填」）上该例未改顺序即通过，即报告落在阻塞的 `receive` 上。
- 候选稿 §5.3 的 E3 形状：本分支测试只用已支持的写法。实测另见：`when (r) { is Ok -> "${r.success.count}" … }` 一类
  窄化后 Result 成功值的插值仍按 SPEC-0992 §9 改用辅助函数；用 `when (r)` 消费 socket 后再写语句的形状（候选稿类别 5）
  测试里改为独立函数。

## 10. 验证记录

本机：Linux 6.18 x86_64，无 IPv6；分支基于 main `936652a9d`。

| 验收项 / 命令（目标与过滤器） | 结果（实际测试数） | 未运行原因 / 复用证据 |
|---|---|---|
| `cargo test -p lang-cli --test native_cli net_` | 66 passed，9 failed：均为本机无 IPv6 的 `environment blocked:`（`net_ipv6_preflight` 3、`net_stream_ipv6` 2、`net_udp_ipv6` 2、本 Spec 新增 `net_udp_connected_ipv6` 2）；本 Spec 新增的 IPv4 测试 15 例全部通过：`net_range` 3、`net_udp_connected` 7、`net_udp_connected_faults` 4、`net_udp_connected_leaks` 程序集自检 1（leaks 本体 1 例只在 macOS 编译） | Linux x86_64；受控故障需 `cc`，模块仅在 Linux 编译 |
| `cargo test -p lang-codegen --lib net` | 14 passed（新增 `net_range_operation_tests` 3、`net_udp_connected_programs` sanitizer 导出 1） | — |
| `cargo test -p lang-frontend --test net_frontend_types` | 12 passed（新增 2） | — |
| `cargo test -p lang-frontend --lib borrow_result_kernel` | 5 passed | Kani 证明本身未在本机运行，见下 |
| Kani `verify_text_primitive_signatures_exhaustive`（49 个原语，标签 44–48） | 未运行 | 本机无 `cargo kani`；待 CI（F6 Kani） |
| Linux ASan／LSan（`net_udp_connected_programs` 6 程序 × 单文件／项目 = 12 例） | ASan 与 LSan 均退出 0、stdout 逐字节等于 expected、stderr 为空 | `KOVEN_SANITIZER_NET_UDP_CONNECTED_ARTIFACTS=… cargo test -p lang-codegen --lib net_udp_connected_programs` 导出，按 `check_native_sanitizers.py` 的 `check_clean_llvm` 步骤（`/opt/llvm21` clang 21）手动编译运行；CI 的 `--linux` 不含 net 程序集 |
| macOS arm64：`native_cli net_range`、`net_udp_connected*`、`net_udp_connected_leaks` | 未运行 | **待 macOS CI** |
| IPv6：`net_udp_connected_ipv6` | 本机 environment blocked | 待 CI |
| `python3 scripts/check_rust_sizes.py --base origin/main`、`python3 scripts/check_docs.py`、`cargo fmt --all -- --check` | 通过（2252 个 Markdown 文件） | — |
| `cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --all-targets -- -D warnings` | 通过 | — |
| `cargo test -p lang-codegen --lib --no-fail-fast` | 4152 passed，0 failed，76 ignored | — |
| `cargo test -p lang-frontend --lib` | 1275 passed，0 failed，15 ignored | — |
| `cargo test -p lang-cli --bins --no-fail-fast` | 100 passed，2 failed：`project::tests` 的 2 例 `unreadable_*`（以 root 运行），环境失败 | — |

### CI 证据回填（2026-12-20，文档收尾）

只读 GitHub Actions 记录，不改代码；作业日志按测试名逐条核对。

| 验收项 / 命令（目标与过滤器） | 结果（实际测试数） | 未运行原因 / 复用证据 |
|---|---|---|
| main `8b2ae43a5`（PR #913 合入）`Targeted Tests (macos-15)` | `native_cli net_*` 72 passed、1 ignored（`net_scope_ipv6` 在套件中忽略，随后单独一步运行通过）；含 `net_range` 3、`net_udp_connected` 6、`net_udp_connected_ipv6` 2、`net_udp_connected_leaks` 2（含 macOS `leaks`） | run 50176867538，job 154740410280，2026-12-17 |
| main `8b2ae43a5` `Targeted Tests (ubuntu-26.04)` | `native_cli net_*` 91 passed、1 ignored；含 `net_udp_connected_ipv6` 2（真实 `[::1]`）、`net_udp_connected_faults` 4；`conformance::net_udp_connected` sanitizer 导出通过 | run 50176867538，job 154740410476，2026-12-17 |
| main `8b2ae43a5` `F6 Kani (lang-frontend rest: 178 harnesses)` | `verify_text_primitive_signatures_exhaustive` VERIFICATION SUCCESSFUL（`tag < 56`）；178／178 | run 50123017409，job 154549910676，2026-12-17 |
| 后续复验：PR #930 头 `81b81476a` `Targeted Tests (macos-15)`／`(ubuntu-26.04)` | 同组测试再次全部通过（macOS `net_*` 87 passed，Linux 107 passed，各 1 ignored 同上） | run 50562388973，job 156016486124／156016486134，2026-12-20 |
| 后续复验：main `358a87e98` `F6 Kani (lang-frontend rest)` | 同一证明扩到 `tag < 62` 后 VERIFICATION SUCCESSFUL，178／178 | run 50568292149，job 156034062766，2026-12-20 |
## 11. 主干双宿主复核

复核 [主干 CI 50457319380 attempt 1](https://github.com/Halckon/Koven/actions/runs/50457319380/attempts/1) 的 `c073a0695` 实际测试日志。
[macOS arm64](https://github.com/Halckon/Koven/actions/runs/50457319380/job/155689690725) 的 `net_range` 三项、`net_udp_connected`、`net_udp_connected_ipv6` 两项及
`net_udp_connected_programs_report_zero_leaks_under_macos_leaks_on_both_entries` 逐名通过。
最后一项使用六个共享程序的两个入口，环境不可测时会失败。[Linux x86_64](https://github.com/Halckon/Koven/actions/runs/50457319380/job/155689690827) 的 IPv6 回环与拒绝两项也通过。

[F6 Kani 50457319326](https://github.com/Halckon/Koven/actions/runs/50457319326/job/155688718411) 在同一提交核验了 `verify_text_primitive_signatures_exhaustive`（标签 0–60，展开界 9），该作业 178 项全部通过。

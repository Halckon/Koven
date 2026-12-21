# SPEC-1033：NET3 带 scope 的 IPv6 地址

> **性质**：交付合同和验收账本 · **状态**：done · **读取时机**：维护 `IpAddr.V6Scoped`、`koven.net` 的端点字与地址数组编码、scope 输入检查或其平台适配时 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | `KOV-P5-NET3` |
| 所属 Phase | 2–5 |
| 语言规范 | 现行 [Guide 13 网络 owner 与 koven.net](../../guide/13-program-runtime-standard-library.md#网络-owner-与-kovennet)（v0.94 启用 `IpAddr.V6Scoped` 与 scope 规则，见 [v0.94 启用账本](../../archive/migrations/v0.94-enablement.md)）；候选稿为项目文件 `koven/proposals/2026-12-16-net3-udp-range-scope-draft.md` §C、§4「C 的编码」、§5.2（审阅基线 main `26e4e1904`，Guide v0.93） |
| 批准依据 | 用户 2026-12-16 21:08 SGT「按建议来」：采用候选稿 §6 全部推荐。本 Spec 实施 C（决定 7：scope 放在新 case `IpAddr.V6Scoped`；决定 8：只用数字编号，Display `fe80::1%2`；决定 9：标准库拒绝 scope 为 0、非链路本地地址带 scope、链路本地地址不带 scope）及决定 10 的 (a)(b)(c)(d)；SPEC-1032 决定「resolve 跳过带 scope 的结果」保持不变 |
| 前置 Spec | SPEC-0927、SPEC-0971、SPEC-0992、SPEC-1031、SPEC-1032 |
| 前置 ADR | 无 |
| 关联 ADR | 无 |
| 阻塞项 | 无（Guide v0.94）。宿主对不存在接口的 errno 已于 2026-12-20 在两宿主 CI 取证（§10「收尾补测（2026-12-20）」），与 Guide「接口不存在一类归 AddressNotAvailable，不保证两宿主同一 kind」的写法相符，Guide 不改 |
| 影响范围 | `lang-frontend`、`lang-codegen`、`lang-cli`（测试）、`lang-std` |
| 语言语义变更 | 是（Guide v0.94） |
| 开发分支 | `feature/net3-scope`（基于集成分支 `feature/net3` `ea5b184b8`）；已与 SPEC-1034 一起合入集成分支 `feature/net3`，经 PR #913 合入 main `8b2ae43a5`，合流后 SPEC-1034 的 `netTcpConnectTimed` 同样取 Long 端点字（共七个端点原语），`netReceiveFromTimed` 沿用 24 字节来源数组 |

前置 Spec 链接：[SPEC-0927](0927-net0-socket-owner-adapter.md)（NET0 地址值、`netLocalAddr` 编码与适配层）、
[SPEC-0971](../../archive/specs/0971-net1-tcp-stream.md)（NET1 `netTcpConnect`、`peer_addr`）、
[SPEC-0992](../../archive/specs/0992-net2-udp-datagram.md)（NET2 `send_to`、`receive_from` 与数组覆盖例外）、
[SPEC-1031](../../archive/specs/1031-net3-udp-connect-range-write.md)（NET3 `udp_connect`、`send_to_range`）、
[SPEC-1032](1032-net3-host-resolution.md)（NET3 `resolve` 跳过带 scope 的结果、`connectHost`）。

## 1. Goal

完成后，`import koven.net.*` 的程序可以用 `IpAddr.V6Scoped(s0, …, s7, scope)` 表示带区域编号（RFC 4007 zone
index，即宿主 `sin6_scope_id`）的链路本地 IPv6 地址：bind、connect、`sendTo` 接受它，`localAddr`、`peerAddr`、
`receiveFrom` 与 `ConnectedUdpSocket.receive` 在宿主报告非零 scope 时返回它而不是 `Unsupported`；scope 放错或缺失
在标准库内统一为 `InvalidInput`，不调用宿主。

## 2. 背景

NET0–NET2 只能表示不带 scope 的 IPv6 地址：输入端无法指定接口，输出端遇到带 scope 的地址报 `Unsupported`，
`receiveFrom` 因此在报文已被取走后失败（Guide 13 数据报接收的明文例外之一）。候选稿 §C 选择在 `IpAddr` 上追加
case 而不是给 `SocketAddr` 加字段：v1 没有默认参数值与二级构造器，追加 case 只影响对 `IpAddr` 的穷尽 `when`。

## 3. 范围与需求

### 3.1 公开表面（`koven/net/net.ko`）

- `IpAddr` 追加第三个 case
  `V6Scoped(s0: UShort, …, s7: UShort, scope: UInt)`；注释声明以后仍可能追加 case，穷尽 `when` 应保留 `else`。
- **相等与哈希**：按 enum 规则自动派生。`V6(fe80::1)`、`V6Scoped(fe80::1, 1)`、`V6Scoped(fe80::1, 2)` 两两不相等，
  作为 Map 键是三个不同的键。不保存接口名。
- **Display**：`V6Scoped` 写作 `<RFC 5952 文本>%<十进制 scope>`（`fe80::1%2`、`fe80::%4294967295`），`SocketAddr`
  写作 `[fe80::1%2]:80`；不用 URI 的 `%25` 转义。`NetError` 的 Display 经 `netSocketText` 同样带 scope。
- **地址族**：`V6Scoped` 属于 IPv6 族（`netFamily` 为 6），与 `V6` 绑定的 socket 收发互不视为地址族不一致。
- flowinfo 发送时一律为 0，接收时忽略。

### 3.2 输入检查（不调用宿主）

`netScopeRejection(ip)` 返回拒绝原因（空串为通过），在调用宿主原语之前检查；`InvalidInput`、`endpoint` 为输入地址：

| 输入 | 描述 |
|---|---|
| `V6Scoped` 且 `scope == 0` | `scope is 0` |
| `V6Scoped` 且首组不在 `fe80::/10`（`s0 & 0xffc0 != 0xfe80`） | `scope on a non-link-local address` |
| `V6` 且首组在 `fe80::/10` | `link-local address requires a scope` |

- 覆盖 `TcpListener.bind`、`TcpStream.connect`、`UdpSocket.bind`、`ConnectedUdpSocket.connect`、`UdpSocket.sendTo`
  的整数组与区间重载。`sendTo` 的顺序为区间检查 → 目标端口 0 → scope；`ConnectedUdpSocket.connect` 为端口 0 → scope。
- `TcpStream.connectHost`：`resolve` 不返回带 scope 的地址，但可能返回不带 scope 的链路本地 IPv6；该地址按上表
  记为一次失败尝试（内部状态 -1，公开 `InvalidInput`「invalid argument」），不调用 `connect`，其后的地址照常尝试；
  它是最后一个地址时错误为 `InvalidInput`，`endpoint` 为该地址。
- 组播地址的 scope 不在范围（候选稿 §7）；`ff02::1%2` 按「非链路本地地址带 scope」拒绝。

### 3.3 输出

- `netDecodeAddr` 读地址数组 `[19..23)` 的网络序 scope：非零为 `V6Scoped`，零为 `V6`。标准库如实反映宿主，
  不对非链路本地地址上的 scope 做改写（垫片伪造的 `[::1%7]:9` 原样返回）。
- `localAddr`、`peerAddr`（`TcpListener`、`TcpStream`、`UdpSocket`、`ConnectedUdpSocket`）、`UdpSocket.receiveFrom`
  与 `ConnectedUdpSocket.receive` 的 `source` 都经此解码。
- `receiveFrom`／`receive` 的「报文已取走、数组前缀可能已被覆盖」例外只剩：来源不是 IPv4/IPv6 地址族
  （`Unsupported`）、来源地址长度不足或计数越界（`Other`），三者只在宿主行为异常时出现。
- `SocketAddr.resolve` 不变：带 scope 的结果仍被跳过，只剩被跳过条目时为 `Unsupported`；`netDecodeAt` 读 19 字节条目。

### 3.4 宿主编码（不新增原语）

- **端点字**：六个端点原语 `netTcpOpen`、`netTcpConnect`、`netUdpOpen`、`netUdpConnect`、`netSendTo`、`netSendToRange`
  的末位标量由 `Int familyPort`（`family << 16 | port`）改为 `Long`：位 0..16 为端口、位 16..32 为 family（4 或 6）、
  位 32..64 为 scope id（IPv4 与无 scope 为 0）。标准源 `netEndpointWord(addr)` 统一构造。候选稿 §4 设想给五个
  helper 各加一个 `i32 scope` 参数；改为加宽既有端点字，形参个数不变（`netSendToRange` 仍为 7，Kani unwind 8 沿用）。
- **runtime `encode_endpoint`**：family = `(word >> 16) & 0xffff`，port = `word & 0xffff`，scope = `word >> 32`
  截为 i32；family 不是 4/6、或 IPv4 带非零 scope 时返回 InvalidInput（纵深防御）；IPv6 把 scope 按宿主字节序写入
  `sockaddr_in6` 偏移 24（`sin6_scope_id`），flowinfo 保持 0。偏移与 `sockaddr_in6` 大小由编译期 `offset_of!`／
  `size_of!` 断言对 `libc` 结构体核对（两宿主相同）。scope 的合法性只在 `net.ko` 检查。
- **地址数组**：`netLocalAddr`／`netPeerAddr` 的数组由 19 扩为 23 字节（`LOCAL_ADDR_SIZE = ENDPOINT_SIZE + 4`），
  `[19..23)` 为网络序 scope（IPv4 写 0）；短于 23 字节不调用宿主、返回 InvalidInput。`receive_from` 的数组由 20 扩为
  24 字节，截断标志移到 `[23]`。`emit_raw_address` 不再在 scope 非零时跳到 Unsupported。`resolve` 的条目仍为 19 字节
  （`ENDPOINT_SIZE`），带 scope 的结果仍跳过。
- **errno**：公共表把 ENODEV（Linux bind 到不存在的接口）与 ENXIO 并入 AddressNotAvailable（候选稿 §4 建议；
  实际 errno 待 CI）。
- SSA 合同（`verify_operation/net.rs`）要求端点字为有符号 64 位；`NetCall` 形态与 LLVM 下降不变，helper 的 LLVM
  签名随之为 `i64 family_port`。

### 3.5 兼容性

追加 enum case 使用户代码中对 `IpAddr` 的穷尽 `when` 编不过；仓库内四处测试程序（`net_stream_ipv6`、`net_udp_ipv6`、
`net_udp_connected_ipv6`、`net_resolve_faults`）已补 `is IpAddr.V6Scoped` 分支，`net.ko` 的五个 `when`（`netIpText`、
`netSocketText`、`netHighWord`、`netLowWord`、`netFamily`）与新增 `netScope`、`netScopeRejection` 均已覆盖。Guide、
教程与 API 示例中没有对 `IpAddr` 的穷尽 `when`。构造 `V4`／`V6`、`SocketAddr(ip, port)` 的代码不受影响。启用账本需写明
迁移（补分支或 `else`）。

## 4. 非目标

候选稿 §7 的排除项：组播与组播地址的 scope、`IPV6_MULTICAST_IF`、广播；flowinfo；地址文本解析与接口名查询
（`if_nametoindex`／`if_indextoname`）；`resolve` 返回带 scope 的结果。Guide 文本已在 v0.94 按候选稿 §C「需要同步改的现行条文」修改。

## 5. 验收标准

Linux 本机（无 IPv6）：

- [x] 原语签名：六个端点原语末位为 Long，以 Long 传入通过、以 Int 值传入被拒绝（`net_frontend_types`
      `endpoint_words_are_long_and_carry_the_scope`）；既有签名单测与 Kani 证明的断言改为 Long。
- [x] SSA 合同：Int 端点字被 verifier 拒绝（`open-int-port`、`send-int-port`、`connect-int-port`）。
- [x] 值语义（单文件／项目，`native_cli net_scope`）：Display、`when` 读 scope、相等、Map 键、`NetError` 显示。
- [x] 输入检查（单文件／项目，`net_scope`）：三类拒绝 × 六个入口，含 `fe80::/10` 边界（`febf::` 拒绝缺 scope，
      `fec0::` 拒绝多余 scope）与端口 0 先于 scope。
- [x] 不调用宿主与编码（LD_PRELOAD 垫片，`net_scope_faults`）：被拒绝的输入之前没有 `socket` 调用；伪 IPv6 描述符上
      bind／connect／sendto（两种）的 `sockaddr_in6` 端口、地址、scope（含 4294967295）、flowinfo 0、长度 28 逐项正确；
      getsockname／getpeername 的 scope 解码为 `V6Scoped`，与同值构造的地址相等。
- [x] errno（垫片）：ENODEV、ENXIO 为 `AddressNotAvailable`，EINVAL 仍为 `InvalidInput`，描述符由 helper 关闭。
- [x] 接收（垫片伪造 `recvmsg` 来源）：`receiveFrom` 与 `ConnectedUdpSocket.receive` 成功返回 `V6Scoped`，地址与 scope 按
      网络序往返（`fe80::1234:5678:9abc:def0%4294967295`），非链路本地地址上的 scope 原样返回；`net_udp_faults` 的
      `scope` 伪造来源由 `Unsupported` 改为成功。
- [x] connectHost（`net_resolve_faults` 垫片）：不带 scope 的链路本地解析结果不调用 `connect`，其后地址照常连接；
      它是最后一个地址时为 `InvalidInput`、`endpoint` 为该地址。

两宿主证据（2026-12-20 按 CI 回填，见 §10「CI 证据回填」）与启用（已完成）：

- [x] Ubuntu CI：`native_cli net_scope_ipv6`（`getifaddrs` 找到的链路本地地址上 UDP、已连接 UDP、TCP 往返；找不到时
      `environment blocked:`）：main `8b2ae43a5` 的 `Scoped IPv6 Link-Local (ubuntu-26.04)`（run 50176867538，job 154740411449）
      先断言 `/proc/net/if_inet6` 有 `eth0` 的 `fe80::` 地址，再以 `--ignored` 运行该例通过。
- [x] macOS：同一测试在 `fe80::1%lo0` 上（`getsockname`／`recvmsg` 返回的地址内部嵌入 scope 已清除、`sin6_scope_id`
      已填）：同一 run 的 `Targeted Tests (macos-15)`（job 154740410280）单独一步以 `--ignored` 运行该例通过；测试断言端点
      Display 为 `<地址>%<编号>` 且与绑定地址相等。所选地址按 `getifaddrs` 顺序取第一个链路本地地址，日志不打印接口名。
- [x] 宿主对不存在接口的 errno（Linux 预期 bind 为 ENODEV；connect、macOS 未知）——待 CI 补探针。2026-12-20 复核：main 上
      没有该真实宿主探针（ENODEV／ENXIO 的分类只由 `net_scope_faults` 垫片覆盖），仍未做。
      2026-12-20 补测：`net_scope_ipv6::a_missing_interface_scope_records_the_host_errno_and_its_mapped_kind_on_both_entries`
      （`#[ignore]`，只在 CI 的两处 scoped IPv6 步骤以 `--show-output` 运行）对 `fe80::1%999999` 分别做 TCP／UDP 的 bind 与
      connect，打印宿主 errno 与 koven kind，并断言 ENODEV／ENXIO 都归 AddressNotAvailable。Linux：bind 为 ENODEV →
      AddressNotAvailable；connect 为 ENETUNREACH → Other（网络不可达，按 Guide 归 Other）。macOS：bind 与 connect 都是
      EINVAL → InvalidInput。宿主在 connect 与 macOS 上不报「接口不存在」一类的错误，Guide 只承诺这一类的归属、并写明
      不保证两宿主同一 kind，故不改 Guide（§10）。
- [x] Kani `verify_text_primitive_signatures_exhaustive`（标签不变，0–49；断言改为 Long）：main `8b2ae43a5` 上
      `F6 Kani (lang-frontend rest)`（run 50123017409，job 154549910676）VERIFICATION SUCCESSFUL，178／178。
- [x] Guide 启用：Guide v0.94（[v0.94 启用账本](../../archive/migrations/v0.94-enablement.md)）；Guide 13 的 scope 输出规则改为返回 `V6Scoped`，
      数据报接收的覆盖例外删去「来源带非零 scope」，Guide 15 新增 v0.94 启用边界。

## 6. 技术方案与边界

- frontend：`type_checking/text_primitive.rs`（签名）、`borrow_result_kernel_kani.rs`（断言）。名称、授权与原语表不变。
- codegen：`ssa/verify_operation/net.rs`（端点字为 Long）、`ssa/model/operation/net.rs`（注释）；
  `llvm/runtime/net.rs`（`encode_endpoint`、`emit_raw_address`、`ENDPOINT_SIZE`／`LOCAL_ADDR_SIZE`／`SCOPE_OFFSET`、
  errno 表）、`runtime/net/{stream,datagram,resolve}.rs`（helper 签名与常量）。LLVM 适配层不变。
- std：`koven/net/net.ko`。
- 测试：`lang-frontend/tests/net_frontend_types.rs`；`lang-codegen/src/ssa/net_{operation,datagram_operation,range_operation}_tests.rs`；
  `lang-cli/tests/native_cli/net_scope.rs`、`net_scope_faults.rs`（仅 Linux，复用 `preload_shim`）、`net_scope_ipv6.rs`，
  以及 `net_udp_faults.rs`、`net_resolve_faults.rs` 与三个 `*_ipv6.rs` 的调整。

### 已知边界（E3，不是 NET3 缺陷）

`net.ko` 的 scope 检查不用 `when` 分支里的 `if … else` 表达式（E3 第 4 类），改为辅助函数内的语句 `if`；
`connectHost` 循环里不新增 String `val`，只携带标量（`fd = -1L` 后条件调用）。本 Spec 的测试程序在辅助函数里用 `?`
取值、外层只对 `Result<Unit, NetError>` 做 `when`（同 SPEC-1032 §6）。`"${addr}"` 插值在这些程序里通过。未改编译器。

## 7. 实施计划

1. [x] 端点字加宽与 runtime scope 编码、地址数组扩展 → 验证：`net_scope_faults`
2. [x] `V6Scoped`、Display、输入检查、解码 → 验证：`net_scope`、`net_scope_faults`、`net_udp_faults`
3. [x] connectHost 与 resolve 的配合 → 验证：`net_resolve_faults`
4. [x] 两宿主证据（Ubuntu IPv6、macOS、Kani）→ 验证：main `8b2ae43a5` CI 与 §11；不存在接口的 errno 见 §10「收尾补测（2026-12-20）」
5. [x] Guide v0.94 启用，Architecture 同步为 Guide 已启用

## 8. 提交计划

| 顺序 | 提交边界 | 建议提交信息 |
|---|---|---|
| 1 | 实现与既有测试调整 | `feat(net): NET3 带 scope 的 IPv6：IpAddr.V6Scoped (SPEC-1033)` |
| 2 | 新增测试 | `test(net): NET3 scope 的值语义、垫片往返与链路本地端到端 (SPEC-1033)` |
| 3 | Spec、索引、依赖图与 Architecture | `docs(spec): SPEC-1033 NET3 带 scope 的 IPv6` |

## 9. 未决问题

- 候选稿 §4 的「各加一个 `i32 scope` 参数」改为加宽既有端点字（§3.4），不影响公开表面；启用时 Guide 不涉及。
- 链路本地判定用 `fe80::/10`（候选稿原文），不是 RFC 4291 更严格的 `fe80::/64`；`fe80:1::1%2` 被接受、交给宿主。
- Linux CI 的 `lo` 没有链路本地地址；`net_scope_ipv6` 依赖 `eth0` 等接口自带的地址。CI 运行 49993000826 证实 Linux
  测试容器没有（Docker 在只有 IPv4 的网络上关闭容器网卡的 IPv6），测试以 `environment blocked:` 失败。用户于
  2026-12-17 决定改 CI。先试在 Targeted Tests 容器加 `--sysctl net.ipv6.conf.{all,default}.disable_ipv6=0`：按接口的
  `eth0` sysctl Docker 拒绝（容器起不来），去掉后容器能起但 CI 运行 50023788086 的 `/proc/net/if_inet6` 仍只有 `lo`
  的 `::1`——Docker 在设置之后才关掉 `eth0` 的 IPv6，而只能经网络的端点选项重开，runner 自建的作业网络 workflow 改不了。
  用户随后选定：撤掉容器设置，`net_scope_ipv6` 按仓库 CI-only 约定加 `#[ignore]`，由 CI 显式运行——macOS 在
  Targeted Tests 里单独一步（`fe80::1%lo0`），Linux 在新作业 `test-net-scope` 里用同一固定工具链镜像、
  `docker run --network host` 共用 runner 本机网络运行；该作业先断言本机有 `fe80::` 地址，并列入 `ci-passed`
  与 `scripts/check_ci_results.py` 的必需作业（待 CI 确认）。已确认：PR #913 合入后 main `8b2ae43a5` 的 CI 中该作业成功，
  `CI Passed` 成功（§10「CI 证据回填」）。

## 10. 验证记录

本机：Linux x86_64，glibc 2.39，无 IPv6（`socket(AF_INET6)` 报 EAFNOSUPPORT）；分支基于 `feature/net3` `ea5b184b8`。

| 验收项 / 命令（目标与过滤器） | 结果（实际测试数） | 未运行原因 / 复用证据 |
|---|---|---|
| `cargo test -p lang-frontend --test net_frontend_types` | 15 passed（新增 `endpoint_words_are_long_and_carry_the_scope`：六个端点原语接受 Long、拒绝 Int） | — |
| `cargo test -p lang-codegen --lib net` | 19 passed（SSA 形状改为默认 Long、`*-int-port` 进入拒绝列表） | — |
| `cargo test -p lang-cli --test native_cli -- net_scope net_udp_faults net_resolve_faults net_values` | 20 passed，1 failed：`net_scope_ipv6` 为 `environment blocked: no configured link-local IPv6 address` | 实现中的定向运行 |
| `cargo test -p lang-frontend --lib --no-fail-fast` | 1275 passed，0 failed，15 ignored | — |
| `cargo test -p lang-codegen --lib --no-fail-fast` | 4157 passed，0 failed，76 ignored | — |
| `cargo test -p lang-cli --tests --no-fail-fast` | 925 passed，12 failed，均为环境失败：`project::tests` 的 `unreadable_*` 2 例（以 root 运行）；无 IPv6 的 `net_ipv6_preflight` 3、`net_stream_ipv6` 2、`net_udp_ipv6` 2、`net_udp_connected_ipv6` 2；`net_scope_ipv6` 1（无链路本地地址，`environment blocked:`）。其中 `native_cli` 587 passed／10 failed，`net_*` 81 passed；新增 `net_scope` 3、`net_scope_faults` 3 与 `net_resolve_faults` 新增 1 例全过；`single_unit_cli` 全过 | 在提交 `6f5f1a348` 上运行 |
| `kovenc build` 直接构建并在 LD_PRELOAD 垫片下手动运行 | 显示／比较、六个入口的拒绝、垫片往返（伪 IPv6 描述符）、ENODEV→AddressNotAvailable、`recvmsg` 伪造宽 scope 的输出与垫片日志均符合期望 | 实现中排查 E3 形状用 |
| `cargo fmt --all -- --check`；`cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --all-targets -- -D warnings` | 通过 | — |
| `python3 scripts/check_rust_sizes.py --base ea5b184b8`；`git diff --check` | 通过（`runtime/net.rs` 967 行，新增与修改文件均 ≤ 1000 行） | — |
| `python3 scripts/check_docs.py` | 通过 | — |
| Kani `verify_text_primitive_signatures_exhaustive` | 未运行（未新增标签，只把六个端点参数断言改为 Long） | 本机无 `cargo kani`；待 CI `F6 Kani (lang-frontend rest)` |
| 真实链路本地往返 `net_scope_ipv6`（UDP、已连接 UDP、TCP） | 未运行（本机无 IPv6） | 待 Ubuntu CI（需要带 scope 的 fe80:: 地址）与 macOS CI（`fe80::1%lo0`，KAME 内嵌 scope 由内核处理） |
| macOS arm64：`net_scope`、`net_scope_ipv6`、主机对不存在接口的 errno | 未运行 | 待 macOS CI；`net_scope_faults` 只在 Linux 运行 |

### CI 证据回填（2026-12-20，文档收尾）

只读 GitHub Actions 记录，不改代码；作业日志按测试名逐条核对。上表「待 Ubuntu CI」「待 macOS CI」「待 CI」各行由此关闭，
不存在接口的 errno 探针除外。

| 验收项 / 命令（目标与过滤器） | 结果（实际测试数） | 未运行原因 / 复用证据 |
|---|---|---|
| main `8b2ae43a5`（PR #913 合入）`Scoped IPv6 Link-Local (ubuntu-26.04)` | `/proc/net/if_inet6` 含 `eth0` 的 `fe80::` 地址；`cargo test --locked -p lang-cli --test native_cli net_scope_ipv6 -- --ignored` 1 passed | run 50176867538，job 154740411449，2026-12-17 |
| main `8b2ae43a5` `Targeted Tests (macos-15)` | 套件中 `net_scope_ipv6` 忽略，单独一步 `-- --ignored` 1 passed；`net_scope` 3 通过 | run 50176867538，job 154740410280，2026-12-17 |
| main `8b2ae43a5` `Targeted Tests (ubuntu-26.04)` | `net_scope` 3、`net_scope_faults` 3 通过 | run 50176867538，job 154740410476，2026-12-17 |
| main `8b2ae43a5` `F6 Kani (lang-frontend rest: 178 harnesses)` | `verify_text_primitive_signatures_exhaustive` VERIFICATION SUCCESSFUL；178／178 | run 50123017409，job 154549910676，2026-12-17 |
| 后续复验：PR #930 头 `81b81476a` | `Scoped IPv6 Link-Local` 与 macOS 单独一步再次通过 | run 50562388973，job 156016486122／156016486124，2026-12-20 |
| 宿主对不存在接口的 errno（bind／connect，两宿主） | 未运行 | main 上没有真实宿主探针；只有垫片分类测试；2026-12-20 已补，见下节 |

### 收尾补测（2026-12-20）

完整 CI 在 `docs/socket-line-closeout` 头 `90d38687b` 全部通过（run 50606195944；`Scoped IPv6 Link-Local (ubuntu-26.04)`
job 156152684000，macOS job 156152684049 的「Scoped IPv6 link-local end-to-end (SPEC-1033, macOS lo0)」步骤）。
`fe80::1%999999` 的宿主记录：

| 宿主 | 操作 | 宿主 errno | koven kind |
|---|---|---|---|
| Linux | TCP bind、UDP bind | 19 ENODEV | AddressNotAvailable |
| Linux | TCP connect、UDP connect | 101 ENETUNREACH | Other |
| macOS | TCP／UDP 的 bind 与 connect | 22 EINVAL | InvalidInput |

两处步骤里该例与链路本地往返测试都通过。

## 11. 主干双宿主复核

复核 [主干 CI 50457319380 attempt 1](https://github.com/Halckon/Koven/actions/runs/50457319380/attempts/1) 的 `c073a0695` 实际测试日志。
[macOS arm64](https://github.com/Halckon/Koven/actions/runs/50457319380/job/155689690725) 与 [Linux 独立 IPv6 作业](https://github.com/Halckon/Koven/actions/runs/50457319380/job/155689690716)
中的 `net_scope_ipv6::scoped_link_local_endpoints_work_end_to_end_on_both_entries` 均实际运行通过。
没有据此推断不存在的接口在两宿主上的 errno。

[F6 Kani 50457319326](https://github.com/Halckon/Koven/actions/runs/50457319326/job/155688718411) 在同一提交核验了 `verify_text_primitive_signatures_exhaustive`（标签 0–60，展开界 9），该作业 178 项全部通过。

### macOS 不存在接口的实际返回值

macOS arm64 上先用接口名和编号双向核对，lo0 编号 1，编号 99 不存在。
以 `fe80::1%1` 的 TCP 和 UDP 绑定为正对照，同一地址改为 `%99`，实际 TCP/UDP
的 bind 和 connect 均返回 EINVAL（22）。复用 `net_scope_faults.rs` 的地址与操作构造，
替换为本机地址、端口并在没有模拟垫片的条件下运行。单文件和项目各四项均为 InvalidInput，
错误保留目标端点。以 `fe80::1%1` 运行 `net_scope_ipv6` 的两种入口，UDP、已连接 UDP 与 TCP
均成功往返。该观测只覆盖这台 macOS 主机。Linux 模拟错误码仍按 §10 单列。

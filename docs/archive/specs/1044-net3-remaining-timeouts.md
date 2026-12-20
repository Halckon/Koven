# SPEC-1044：NET3 剩余超时重载

> **性质**：交付合同和验收账本 · **状态**：done · **读取时机**：维护 `TcpStream` 区间读写与 `connectHost` 的带时限重载、`UdpSocket.sendTo`／`ConnectedUdpSocket.send` 的带时限重载、`netSendToTimed`／`netSendTimed` 原语与 `koven.net.send_to_timed`／`send_timed` runtime helper 时 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | `KOV-P5-NET3` |
| 所属 Phase | 2–5 |
| 语言规范 | 现行 [Guide 13 网络 owner 与 koven.net](../../guide/13-program-runtime-standard-library.md#网络-owner-与-kovennet)（v0.98 启用本 Spec 的八个重载，见 [v0.98 启用账本](../migrations/v0.98-enablement.md)；v0.97 的七个带时限重载与 `TimedOut` 见 [SPEC-1034](1034-net3-timeouts-runtime.md)）。候选稿为项目文件 `koven/proposals/2026-12-19-net3-remaining-timeouts-draft.md`（基线 main `920da6f0d`，Guide v0.97） |
| 批准依据 | 用户 2026-12-19「开始做」：做 SPEC-1034 §4 留下的区间读写、connectHost、sendTo／send 超时。2026-12-19 09:56 SGT「按建议来」：候选稿问题 1 取 A（connectHost 一个截止时间覆盖整次调用，按剩余地址平分），问题 2 取 A（UDP 发送超时做，阻塞路径以运行时注入证明）。沿用前序候选稿决定 1–7（`Duration`、同名重载、非正时长立即 `TimedOut`、`TimedOut` 只表示调用方时限）。用户 2026-12-19 12:50 SGT「启用并合入」：Guide 取下一个空号 v0.98 启用 |
| 前置 Spec | SPEC-1031、SPEC-1032、SPEC-1034 |
| 前置 ADR | 无 |
| 关联 ADR | [ADR-0026](../../adr/accepted/0026-linux-x86-64-native-host.md) |
| 阻塞项 | 无（Guide v0.98） |
| 影响范围 | `lang-frontend`、`lang-codegen`、`lang-std`、`lang-cli`（测试） |
| 语言语义变更 | 是（Guide v0.98）：`koven.net` 新增八个带 `timeout: koven.time.Duration` 的公开重载，不新增 `NetErrorKind` case |
| 开发分支 | `feature/spec-1044-remaining-timeouts`（基于 main `920da6f0d`，启用前合入 main `a590993bb`），经 PR #928 合入 main `fbf54e6fa` |

前置 Spec 链接：[SPEC-1031](1031-net3-udp-connect-range-write.md)（区间读写、已连接 UDP、`send_to_range`）、
[SPEC-1032](1032-net3-host-resolution.md)（`connectHost`、解析）、[SPEC-1034](1034-net3-timeouts-runtime.md)（截止时间、
带时限原语、`TimedOut`）。

## 1. Goal

完成后 `koven/net/net.ko` 另有八个带 `timeout: koven.time.Duration` 的公开重载（Guide v0.98 启用），规则与 SPEC-1034 的七个一致：

- `TcpStream.read(&buffer, start, end, timeout)`、`write(bytes, start, end, timeout)`、`writeAll(bytes, start, end, timeout)`；
- `TcpStream.connectHost(host, port, timeout)`（companion）；
- `UdpSocket.sendTo(bytes, addr, timeout)`、`sendTo(bytes, start, end, addr, timeout)`；
- `ConnectedUdpSocket.send(bytes, timeout)`、`send(bytes, start, end, timeout)`。

## 2. 背景

SPEC-1034 §4 把这三组留作后续：区间读写的原语已是区间形态，只差标准源接线；`connectHost` 没有定义时限如何覆盖解析与
多个地址；`sendTo`／`send` 在前序候选稿决定 5 中排除，理由是 UDP 发送只等本机队列。用户 2026-12-19 要求补齐。

## 3. 范围与需求

### 3.1 共同规则

- 输入规则先于时限：区间越界（「invalid byte range」）、目标端口 0、scope 不合法、主机名不合法都返回 `InvalidInput`，
  即使时长非正，也不读时钟、不调用宿主。
- 非正时长在输入规则之后立即 `TimedOut`，不读时钟、不调用宿主。
- `operation`、`endpoint` 与描述文本同无时限接口；`TimedOut` 的描述为「timed out」。

### 3.2 区间读写

- 空区间同整数组重载：`read`／`write` 返回 `Ok(0)`、`writeAll` 返回 `Ok`，不等待（先于时限检查）。
- 超时后状态同整数组重载：`read` 到期时区间内外都不变、不消费字节；`write` 有进度即 `Ok(n)`；`writeAll` 各次发送共用
  一个截止时间，到期时可能已交出区间的前缀，长度不报告。
- 整数组的带时限私有入口改为以 `[0, size)` 转调区间入口，行为不变。

### 3.3 connectHost

- 主机名规则先于时限；截止时间在解析之前取（整次调用一个截止时间）。非正时长立即 `TimedOut`，不解析。
- 解析（`getaddrinfo`）不可中途打断；之后按返回顺序尝试。第 k 次尝试的截止时间为
  `now + (deadline - now) / 剩余地址数`，最后一个地址为 `deadline`。某次尝试超时（或失败）而后面还有地址时继续下一个。
- 尝试前若已到期，该地址记为一次 `TimedOut`（不调用宿主），不再尝试后面的地址。
- 全部失败时返回最后一次尝试的错误，`endpoint` 为该地址；成功规则、scope 处理同无时限 `connectHost`。
- 「现在」由 `netDeadline(1) - 1` 读出（`netNow`），不新增原语。

### 3.4 UDP 发送

- 新增两个隐藏原语，授权只认 net 标准源，借用同无时限形态（token 与数组共享借用），末尾多一个 Long 截止时间：
  `netSendToTimed(handle, bytes, start, end, high, low, endpoint, deadline): Long`、
  `netSendTimed(handle, bytes, start, end, deadline): Long`。Kani 标签 59、60（追加，不重排）。
- runtime `koven.net.send_to_timed`／`send_timed` 由 `define_send_to`／`define_send` 的带时限变体产出：输入检查（端点编码与
  地址族、区间、getsockname 族比较）先于时限；之后进入 SPEC-1034 的等待循环（到期不调用 `poll`／`sendto`／`send`，直接
  -11），就绪后一次带 `MSG_DONTWAIT` 的发送，并在其前后临时打开 `O_NONBLOCK`（与 `write_timed` 共用
  `emit_nonblocking_send`），EAGAIN 与 EINTR 回到等待、不重置截止时间。整报语义与错误映射同无时限形态。
- 空区间照常发零长度报文（同无时限接口），但非正时长仍先返回 `TimedOut`。
- 超时表示该报文没有发出（报文不可分）。

## 4. 非目标

解析本身的时限（`getaddrinfo` 不可打断）；Happy Eyeballs（并行尝试）；取消、异步、socket 级默认超时；Windows。其中解析本身的时限已由
[SPEC-1045](1045-net3-resolve-timeout.md) 补齐（Guide v0.99）。

## 5. 验收标准

- [x] 区间读写：两入口端到端程序 `timeout_range`（读超时不早返回、区间内外不变；越界先于时限；空区间不等待；非正时长
      对非空区间立即 `TimedOut` 且对端收不到字节；正常时限内只发、只写区间；`writeAll` 区间到期时对端收到区间前缀）。
- [x] connectHost：两入口端到端程序 `timeout_connect_host`（经主机名连上；零与负时长 `TimedOut` 且监听器上没有排队连接；
      空主机名、方括号开头的主机名在非正时长下仍为 `InvalidInput`）；挂起端口测试（Linux backlog、macOS pf）另验
      `connectHost` 到期、不早返回、`RLIMIT_NOFILE = 32` 下 50 轮全部 `TimedOut`。
- [x] connectHost 时限平分：手动验证（§10），不入 CI。
- [x] UDP 发送：两入口端到端程序 `timeout_udp_send`（时限内整报与区间报文送达、空区间发零长度报文；零与负时长
      `TimedOut` 且接收方收不到；端口 0、scope、区间在非正时长下仍为 `InvalidInput`；Display 同无时限接口）；运行时注入
      （`timed_driver.c` 的 `udp-send-to`／`udp-send` 模式）覆盖永不可写到期、EINTR 与虚假就绪不重置截止时间、到期不调用
      宿主、输入检查先于时钟、空区间、错误映射、`O_NONBLOCK` 恢复；`conformance::net_timed` 计数迹线 `sendto=0 send=0`。
- [x] Linux ASan／LSan：timeout 程序集 9 程序 × 两入口全部干净（§10）。
- [x] macOS：`net_timeout` 两入口、`net_timeout_leaks`（9 程序 0 泄漏）、runtime 注入（含 UDP 发送模式）、pf 挂起步骤中的 connectHost：CI 通过（§10）。
- [x] Kani `verify_text_primitive_signatures_exhaustive`（标签 59、60，unwind 9）：CI 通过（§10）。
- [x] Guide 13／15 启用：Guide v0.98（启用时 main `a590993bb` 为 v0.97，取下一个空号），冻结 v0.97 快照并登记
      [v0.98 启用账本](../migrations/v0.98-enablement.md)（§10「启用」）。

## 6. 技术方案与边界

- frontend：`register_net_names` 追加两个隐藏符号；`StandardPrimitiveKind` 追加 `NetSendToTimed`、`NetSendTimed`。
- codegen：`NetCall` 追加 `SendToTimed`、`SendTimed`；runtime 新文件 `net/address.rs`（`define_address_query` 与
  `emit_raw_address` 原样移出 `runtime/net.rs`，以满足行数门禁）；`deadline.rs` 新增共用的 `emit_nonblocking_send`。
- 标准源：`netTimedReadRangeInto`、`netTimedWriteRangeOnce`、`netTimedWriteRangeEvery`、`netTimedConnectHost`、`netNow`、
  `netTimedSendDatagram`、`netTimedSendConnected`。

## 7. 实施计划

1. [x] 区间读写接线与端到端程序 → `native_cli net_timeout`
2. [x] UDP 带时限发送原语、runtime、注入测试、标准源与端到端 → `runtime::net::deadline`、`conformance::net_timed`
3. [x] connectHost 平分时限 → `native_cli net_timeout`、手动平分验证
4. [x] 两宿主证据（macOS、Kani）→ CI 通过
5. [x] Guide 启用 → Guide v0.98，`python3 scripts/check_docs.py`

## 8. 提交计划

| 顺序 | 提交边界 | 提交 |
|---|---|---|
| 1 | 区间读写超时 | `db8b03ba8` |
| 2 | UDP 发送超时 | `c4906fc5b` |
| 3 | connectHost 超时 | `a7b2ad1be` |
| 4 | Spec 与架构文档 | `64608e7b1`、`ca2206a1e` |
| 5 | Guide v0.98 启用 | 本提交 |

## 9. 未决问题与已知边界

- 回环 UDP 发送不会阻塞（报文立即交给接收方，接收缓冲满即丢弃），端到端只能验证立即超时与时限内送达；真实等待到期
  的路径只由运行时注入证明（用户 2026-12-19 选 A）。
- connectHost 的解析不计时：解析结束时已过期才返回 `TimedOut`，所以调用可能比时长更久（只差解析耗时）。已由
  [SPEC-1045](1045-net3-resolve-timeout.md) 补齐（Guide v0.99）：解析与连接共用同一截止时间。
- connectHost 平分只在手动环境验证（需要一个名字解析出两个回环地址、前一个挂起）；CI 只覆盖单地址到期。

## 10. 验证记录

本机 Linux x86_64，分支 `feature/spec-1044-remaining-timeouts`。

| 验收项 / 命令 | 结果 | 说明 |
|---|---|---|
| `cargo test --locked -p lang-cli --test native_cli net_timeout` | 11 passed（9 个程序两入口、程序集自检、挂起端口 connect／connectHost） | — |
| `cargo test --locked -p lang-cli --test native_cli net_` | 93 passed，9 failed，1 ignored（UDP 发送提交时）；9 例为本机无 IPv6 的既有 `environment blocked:` | — |
| `cargo test --locked -p lang-codegen --lib net` | 33 passed | — |
| `cargo test --locked -p lang-codegen --features loan-observation-test-support --lib llvm::runtime::net` | 9 passed（含新 `timed_udp_sends_wait_for_writability_and_send_whole_datagrams`） | — |
| `cargo test --locked -p lang-frontend --test net_frontend_types`、`--lib type_checking` | 18 passed；118 passed，1 ignored | — |
| `phase2_replay`、`loan_kernel/rust`（`--offline`） | 564、124 passed，0 failed | UDP 发送提交时 |
| Linux ASan／LSan（`KOVEN_SANITIZER_NET_TIMEOUT_ARTIFACTS=… cargo test -p lang-codegen --lib net_timeout_programs` 导出后按 `check_clean_llvm` 手动编译运行，`a7b2ad1be` 之后） | 18／18：9 程序 × 单文件／项目，ASan 与 LSan 均退出 0、stdout 逐字节等于 expected、stderr 为空 | CI 的 `--linux` 不含 net 程序集（同 SPEC-1034） |
| 手动 connectHost 平分：`/etc/hosts` 临时加 `koven-split` → 127.0.0.3、127.0.0.1（解析顺序 127.0.0.1 在前），127.0.0.1:P 为 backlog 填满的监听器，127.0.0.3:P 正常监听；`connectHost("koven-split", P, 600.milliseconds)` | 连上 127.0.0.3:P，耗时 300 ms（第一个地址分到一半）；`0.seconds` 立即 `TimedOut`、耗时 0 ms | 事后恢复 `/etc/hosts`，脚本不入仓 |
| `a7b2ad1be` 之后复跑：`native_cli net_ --no-fail-fast` | 94 passed，9 failed，1 ignored；9 例同上为本机无 IPv6 | — |
| `conformance_gate.py --baseline conformance/baseline-aef3f4f8.tsv`、`check_api_examples.py --cli target/debug/kovenc`、`check_tutorial.py` | probes 199／199，programs 13／13，regression 0；通过；43 例执行 | — |
| `python3 -m pytest scripts/tests -k 'not u0'`、`guide_litmus`、`lang-std` | 1273 passed，1 skipped；23；1 passed | — |
| `cargo fmt --all -- --check`、`cargo clippy --locked -p lang-frontend -p lang-codegen -p lang-cli --all-targets -- -D warnings`、`check_docs.py`、`check_rust_sizes.py --base origin/main`、`gen_spec_dag.py` | 通过 | — |
| 完整 CI（workflow_dispatch run 50438394678，头 `64608e7b1`） | 19 作业成功、1 个按条件跳过。macOS Targeted Tests：`net_timeout` 11 例与 `net_timeout_leaks`（9 程序 × 两入口 0 泄漏）通过，runtime `timed_udp_sends_wait_for_writability_and_send_whole_datagrams` 通过；pf 步骤打印 `stalled connect via KOVEN_STALLED_CONNECT_PORT=47391`，含 connectHost 到期与 50 轮 | — |
| Kani（Parser Formal F6 run 50438396424） | 全部作业成功；`lang-frontend heavy` 7 个 harness（含 `verify_text_primitive_signatures_exhaustive`）全部 VERIFICATION SUCCESSFUL | — |
| Kernel Prototype（run 50438398218） | 成功 | — |

### 启用（2026-12-19，Guide v0.98，合入 main `a590993bb` 后）

本机同上。只改文档：Guide 13 网络表（connect 行并入带时限 `connectHost`，TCP 读写行并入三个区间形态，新增 UDP 发送一行）、
「超时」两段与解析段；Guide 15 新增 v0.98 启用边界；冻结 v0.97 快照（十六页仅机械调整外部相对链接，反向还原逐页一致）。

| 验收项 / 命令（目标与过滤器） | 结果（实际测试数） | 未运行原因 / 复用证据 |
|---|---|---|
| `python3 scripts/check_docs.py`、`python3 scripts/gen_spec_dag.py` | 通过；DAG 无变化 | Guide 13 恰为 800 行（入口上限 800） |
| `python3 scripts/check_api_examples.py --cli target/debug/kovenc`、`python3 scripts/check_tutorial.py` | 通过；43 例执行 | — |
| `cargo test --locked -p lang-frontend --test guide_litmus` | 23 passed | — |
| `python3 -m pytest scripts/tests -k 'not u0'` | 1273 passed，1 skipped，32 deselected | — |
| v0.97 快照反向还原（`](../../../` → `](../`）与 main `a590993bb` 的 `docs/guide/` 逐页比较 | 16／16 一致 | — |
| 实现、运行时与两宿主证据 | 未重跑 | 本次不改代码，复用上表与完整 CI（run 50438394678） |

### 合入（2026-12-19，PR #928）

| 验收项 / 命令（目标与过滤器） | 结果（实际测试数） | 未运行原因 / 复用证据 |
|---|---|---|
| PR #928 最终头 `4b25a9cdf` 的完整 CI | `CI Passed` 成功；`Targeted Tests (macos-15)`、`(ubuntu-26.04)`、`Scoped IPv6 Link-Local`、`F6 Kani (lang-frontend rest)` 均成功 | run 50449431367（macOS job 155666494203），2026-12-19；PR 合入 main `fbf54e6fa`（Guide v0.98）。2026-12-20 文档收尾时回填 |
## 11. UDP 目标地址族与超时的优先级

基点上，IPv4 绑定的套接字向 IPv6 地址发送时，整数组的零时限和空区间的负时限均在两个入口
先返回 TimedOut。`UdpSocket` 现在保留绑定时的地址族，四个 `sendTo` 重载依次检查区间、端口、
scope 与目标地址族，合法输入才进入时限判断。地址族不一致时均返回 InvalidInput。

macOS arm64 的 `lang-cli --test native_cli` 定向选取 `net_timeout` 的发送、非正时限与接收，
`net_udp`、`net_udp_ipv6`、`net_udp_datagram`、`net_range` 的 UDP 发送、
`net_listener` 和 `net_scope` 的拒绝对照，共 33 项通过，含真实 IPv4/IPv6 回环。
`lang-codegen --lib` 的 `net_timed_private_entries_time_out_and_keep_state` 与
`net_timed_nonpositive_timeouts_never_reach_the_host` 通过。测试驱动记录零次读时钟、零次
发送，两次 getsockname 均属 localAddr。`lang-std --lib` 资产检查 1 项通过。
旧表的 Linux 与 CI 结果只属于其原始头。本次补充分支未在本地重跑 Linux。

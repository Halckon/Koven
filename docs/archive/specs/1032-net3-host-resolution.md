# SPEC-1032：NET3 主机名解析

> **性质**：交付合同和验收账本 · **状态**：done · **读取时机**：维护 `SocketAddr.resolve`、`TcpStream.connectHost`、`NetErrorKind.HostNotFound`、`netResolve` 原语或其平台适配时 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | `KOV-P5-NET3` |
| 所属 Phase | 2–5 |
| 语言规范 | 现行 [Guide 13 网络 owner 与 koven.net](../../guide/13-program-runtime-standard-library.md#网络-owner-与-kovennet)（v0.94 启用主机名解析与 `HostNotFound`，见 [v0.94 启用账本](../../archive/migrations/v0.94-enablement.md)）；候选稿为项目文件 `koven/proposals/2026-12-16-net3-dns-draft.md` §1–§5（审阅基线 main `26e4e1904`，Guide v0.93） |
| 批准依据 | 用户 2026-12-16「按建议来」：采用候选稿 §6 八项推荐（宿主 `getaddrinfo`；公开 `SocketAddr.resolve` 与 `TcpStream.connectHost`；结果为宿主顺序、两族、去重保留首次、最多 64 个、Ok 不为空的 `Array<SocketAddr>`；新增 `HostNotFound`（EAI_NONAME／NODATA／ADDRFAMILY），EAI_AGAIN 等归 `Other`；标准库拒绝空串、NUL、超长、非 ASCII 与 `[` 开头，数字字符串交给宿主；带 scope 的 IPv6 结果跳过，全部被跳过为 `Unsupported`；connectHost 逐个尝试、全部失败报最后一次，不做 Happy Eyeballs；IO2 例外扩展到 `getaddrinfo`／`freeaddrinfo`，无超时先交付，E3 五类形状不作门禁）。Guide 版本号启用时取 main 的下一个空号 |
| 前置 Spec | SPEC-0927、SPEC-0971、SPEC-0992 |
| 前置 ADR | 无 |
| 关联 ADR | [ADR-0026](../../adr/accepted/0026-linux-x86-64-native-host.md)（Linux x86_64 + glibc 动态链接，决定可直接用系统解析器） |
| 阻塞项 | 无（Guide v0.94）。§5 末项「受控 hosts 的真实路径」已于 2026-12-20 入 CI（§10「收尾补测（2026-12-20）」） |
| 影响范围 | `lang-frontend`、`lang-codegen`、`lang-cli`、`lang-std` |
| 语言语义变更 | 是（Guide v0.94） |
| 开发分支 | `feature/net3-dns`（第 1–4 步）；集成分支 `feature/net3`（与 SPEC-1031 本地合流验证），经 PR #913 合入 main `8b2ae43a5` |

前置 Spec 链接：[SPEC-0927](0927-net0-socket-owner-adapter.md)（NET0 owner、release token 与适配层）、
[SPEC-0971](../../archive/specs/0971-net1-tcp-stream.md)（NET1 TCP 流与 `netTcpConnect`）、
[SPEC-0992](../../archive/specs/0992-net2-udp-datagram.md)（NET2 UDP：多 loan 原语形态、内部状态码 -10 的先例、共用垫片与 `leaks` 检查）。

## 1. Goal

完成后，`import koven.net.*` 的程序可以在 Linux x86_64 与 macOS arm64 上用
`SocketAddr.resolve(host, port)` 经宿主 `getaddrinfo` 把主机名解析为一组带调用方端口的数字 `SocketAddr`，
或用 `TcpStream.connectHost(host, port)` 按解析顺序逐个连接直到成功；宿主明确答复「没有这个名字」时得到
`NetErrorKind.HostNotFound`。所有既有接口仍只接受数字地址。

## 2. 背景

NET0–NET2（SPEC-0927、0971、0992）只接受数字地址，Guide 13 明确「不做 DNS」。候选稿 §5.1 查明原生产物
动态链接 glibc（Linux）与 libSystem（macOS），系统解析器因此能按 nsswitch、systemd-resolved、mDNS 与企业
DNS 配置工作，不必自带 DNS 客户端。

NET3 不新增编译路径、语法与诊断码：沿用普通 Unit → SSA Refine、单一 `Operation::Net` 与授权标准源
`koven/net/net.ko`，只追加一个隐藏原语、一个 runtime helper、一个公开 `NetErrorKind` case 与公开 Koven
源码表面。

## 3. 范围与需求

候选稿 §5.5 的第 1–4 步在 `feature/net3-dns` 上交付；第 5 步（Guide 启用）已随 v0.94 完成。

### 3.1 第 1 步前置探针（已完成，直接采用）

- `Array<SocketAddr>`：标准库能用 `Array<SocketAddr>(count, { i -> ... })` 构造值类数组、放进
  `Result` 按值返回，用户 `for` 遍历与下标读取均通过。
- `connectHost` 循环形状：循环内只携带标量（描述符或负状态码、最后尝试的下标），成功时把下标设到末尾
  退出循环，循环之后再 `netAdopt` 发布资源（与 `TcpStream.connect` 同一形状）。候选稿 §5.1 设想的「循环内
  发布并立即返回」没有采用：标量形状无需新的所有权证明，且与既有 `connect` 一致。
- 原语签名：`netResolve(host: String, inout raw: Array<UByte>): Long`，共享借用 String、独占借用数组
  （下标 1），符合既有 `exclusive_operand` 形态，不需要新的借用形状。

### 3.2 第 2 步：runtime helper（`runtime/net/resolve.rs`）

`i64 koven.net.resolve(ptr host, i64 host_len, ptr raw, i64 raw_len)`，平台无关合同写在模块注释：

- `raw_len < 19`、`host_len ≤ 0` 或 `host_len > 254` 时不调用宿主，返回 InvalidInput（`net.ko` 已先校验，
  这里只防越界）。主机名复制进 entry 块的 256 字节栈缓冲并补 NUL。
- 一次 `getaddrinfo(name, NULL, &hints, &res)`：hints 为 `AF_UNSPEC`、`SOCK_STREAM`、flags 0（不设
  `AI_ADDRCONFIG`、`AI_V4MAPPED`、`AI_CANONNAME`），服务参数为 NULL，端口一律由 `net.ko` 写入。
- 失败按宿主 EAI 码分类（表见 §3.4）；失败时宿主未分配链表，不调用 `freeaddrinfo`。
- 成功时按链表顺序遍历：只取 `AF_INET`／`AF_INET6` 且 `ai_addr` 非空、`ai_addrlen` 不短于该族
  sockaddr 的条目，跳过 `sin6_scope_id` 非零的 IPv6；每条按 `netLocalAddr` 的 19 字节编码（端口位为 0）
  写入 `raw[count * 19..]`，与已写入条目逐字节比较，重复则不计入（保留第一次出现的位置）；写满
  `min(raw_len / 19, 64)` 条即停止遍历。遍历结束恰好调用一次 `freeaddrinfo`。返回条数；一条也不剩时返回
  Unsupported（-5）。
- 宿主成功却给出空链表（违约）时不调用 `freeaddrinfo`（BSD 实现不接受空指针），返回 Other。
- **两宿主差异只在常量**：`struct addrinfo` 的字段偏移与大小取自编译器构建时 `libc` 结构体定义
  （`offset_of!`）：glibc 为 `ai_addr`@24、`ai_canonname`@32，BSD／macOS 两者顺序相反。EAI 常量取自
  `libc`（glibc 为负、macOS 为正）；`libc` 未给所有目标定义 `EAI_ADDRFAMILY`，按 `cfg(target_os)` 写出
  （Linux -9，macOS 1）。`resolve_tests` 用 `cc` 编译只含 `<netdb.h>` 的 C 程序打印实际偏移与常量，
  逐项与 runtime 表核对（Linux 本机通过，macOS 待 CI）。
- 系统调用只在 `runtime/net.rs` 及其子模块声明与调用；所有 alloca 在 entry 块（`entry_alloca`）。

### 3.3 第 3、4 步：标准库表面（`koven/net/net.ko`）

- `SocketAddr` 增加 companion：
  `public fun resolve(host: String, port: UShort): Result<Array<SocketAddr>, NetError>`。
  借用 `host`；同步阻塞；成功时数组至少一个元素，宿主顺序，两族都可能出现，重复只保留第一次出现，最多 64 个，
  每个都带 `port`。端口 0 合法。
- `TcpStream` companion 增加 `public fun connectHost(host: String, port: UShort): Result<TcpStream, NetError>`：
  先按 `resolve` 解析，再按返回顺序对每个地址调用一次标量原语 `netTcpConnect`；第一个成功的描述符交付
  唯一流 owner，之后的地址不再尝试；失败的尝试由 `tcp_connect` helper 自行关闭描述符（SPEC-0971）。
  全部失败时返回最后一次尝试的错误，`endpoint` 为该地址，`kind` 与描述取自这次尝试。不做 Happy Eyeballs。
- `NetErrorKind` 末尾追加 `HostNotFound`（第十个 case）。仓库内对 `NetErrorKind` 的 `when` 均带 `else`，
  `NetError` 的 Display 不打印 kind，无需其他改动。
- **主机名校验**（`netHostRejection`，不调用宿主，`InvalidInput`、`endpoint` 为 null）：空串
  （`host name is empty`）；超过 253 字节、末尾为点时超过 254 字节（`host name is longer than 253 bytes`）；
  以 `[` 开头（`host name starts with a bracket`）；含 NUL（`host name contains NUL`）；含 ≥ 0x80 的字节
  （`host name is not ASCII`）。数字字符串与其他名字原样交给宿主。
- 校验按字节读 String，`net.ko` 因此同 `koven.io.File` 一样另被授予文本原语（`authorize_text_source`，
  CLI 的 `standard_sources.rs` 与 sanitizer 导出同步）。
- `netResolveAll` 分配 `Array<UByte>(64 * 19)`，调用 `netResolve`，再用
  `Array<SocketAddr>(count, { i -> netDecodeAt(raw, i * 19, port) })` 解码。
- 不插值 Display 值（同 NET1、NET2 的标准源约束）；描述文本只为便于阅读，附主机名，不是分支合同。

### 3.4 错误分类与内部状态码

| 宿主报告 | 内部状态 | 公开 kind | 描述 |
|---|---|---|---|
| EAI_NONAME、EAI_NODATA、EAI_ADDRFAMILY | -12 | HostNotFound | `host not found: <host>` |
| EAI_AGAIN | -13 | Other | `temporary failure in name resolution: <host>` |
| EAI_FAIL | -14 | Other | `name server failure: <host>` |
| EAI_MEMORY | -15 | Other | `out of memory: <host>` |
| EAI_SYSTEM（errno 不公开） | -16 | Other | `system error: <host>` |
| 其他 EAI 码 | -6 | Other | `name resolution failed: <host>` |
| 成功但全部被跳过 | -5 | Unsupported | `only scoped addresses: <host>` |
| 成功但空链表（宿主违约） | -6 | Other | `name resolution failed: <host>` |

-12..-16 只由 `netResolve` 产生，`net.ko` 用独立的 `netResolveError` 映射，`netStatusError` 不变。
**-11 留给并行的 NET3 超时工作**（候选稿 §5.1 原拟 -11 主机未找到、-12 暂时失败、-13 解析器失败，按
协调要求整体后移，并把解析器失败细分为三个只区分描述的状态）。`connectHost` 解析阶段失败时
operation 为 `TcpStream.connectHost`、`endpoint` 为 null；连接阶段沿用 `netStatusError`。

### 3.5 隐藏原语与编译器接入

- frontend：`register_net_names` 追加隐藏符号 `netResolve`；`StandardPrimitiveKind::NetResolve`，签名
  `(String, Bytes) -> Long`，`exclusive_operand(1)`，授权只认 `primitive_sources.net`。用户源命名报 L0080。
- codegen：`NetCall::Resolve { host, raw }`（两个 loan：String 共享、数组独占，不取 token）；refine 在
  `scalar_text.rs` 接入；操作合同要求共享 String loan、独占字节数组 loan、结果 Long；所有权效果为 loan 在调用
  时活跃；渲染名 `net.resolve`。LLVM 下降以 String view 的字节指针与长度、数组指针与长度调用 helper。
- Kani：`borrow_result_kernel_kani` 的签名证明加入 `NetResolve`。本分支原用标签 50（`tag < 51`）；在集成
  分支 `feature/net3` 与 SPEC-1031（标签 44–48）合流后改为**标签 49**、`tag < 50`，共 50 个原语，形参上界
  7、unwind 8 沿用 SPEC-1031。

## 4. 非目标

候选稿 §0 的明确排除项：反向解析、规范名、SRV/MX/TXT 等记录、服务名到端口、Happy Eyeballs 与并行连接、
解析超时与取消（NET3 超时草案）、异步解析、IDN 转换、自定义解析器、DoH、resolv.conf 读写、结果缓存、
`bind`／`sendTo` 的按名字版本、`UdpSocket` 的按名字便捷函数、mDNS 行为保证；带 scope 的 IPv6（scoped IPv6
草案）；严格数字地址解析（以后的 `IpAddr` 文本接口）。

## 5. 验收标准

第 1–4 步（Linux 本机）：

- [x] 原语签名与授权：用户源命名 `netResolve` 报 L0080；缺 `&` 报 L0122；主机名非 String、数组非 UByte
      被拒绝（`net_frontend_types`）；原语表、签名与独占下标单测（`type_checking` 与 `borrow_result_kernel_tests`）。
- [x] SSA 合同：`net_resolve_operation_tests` 覆盖正例校验与确定性渲染（`net.resolve`），verifier 拒绝独占的
      主机名 loan、以字节数组充当主机名、共享的地址数组 loan、Int 结果（`host-exclusive`、`host-bytes`、
      `raw-shared`、`int-result`）与已结束的地址数组 loan（`raw-ended`）。
- [x] ABI 核对：`resolve_tests` 用宿主 `<netdb.h>` 核对 `struct addrinfo` 大小与 5 个偏移、7 个 EAI 常量及其
      状态映射（Linux）。
- [x] 解析正例（单文件／项目，`native_cli net_resolve`）：`127.0.0.1`、`::1`、`0.0.0.0` 各恰好一条且带调用方端口；
      `localhost` 含 127.0.0.1 且每条端口为请求端口（不断言有无 `::1`），重复解析 100 轮；`.invalid` 名字失败为
      `HostNotFound` 或 `Other`（沙箱一律答 NXDOMAIN，不作分类证据）、`endpoint` 为 null。
- [x] 输入校验（单文件／项目）：空串、NUL、非 ASCII、`[::1]`、254 字节无末尾点为 `InvalidInput`，垫片日志为空
      （未调用宿主）；253 字节与 254 字节带末尾点交给宿主。
- [x] 错误分类（LD_PRELOAD 垫片，单文件／项目）：EAI_NONAME／NODATA／ADDRFAMILY → `HostNotFound`；AGAIN、FAIL、
      MEMORY、SYSTEM、BADFLAGS → `Other`，描述各异；每次恰好一次 `getaddrinfo`，hints 为
      `AF_UNSPEC`／`SOCK_STREAM`／flags 0、服务参数 NULL，失败路径不调用 `freeaddrinfo`。
- [x] 顺序、去重与跳过（垫片）：宿主顺序原样保留，重复只留第一次，带 scope 的 IPv6 与 `AF_UNIX` 条目被跳过；
      只剩被跳过条目时为 `Unsupported`；成功路径恰好一次 `freeaddrinfo` 且释放的是宿主链表；成功但空链表为
      `Other` 且不调用 `freeaddrinfo`。
- [x] 上限（垫片）：150 条（75 个不同地址，两两重复）得到前 64 个不同地址，顺序不变。
- [x] connectHost（垫片 + 宿主监听）：第一个地址拒绝、第二个监听时恰好两次 connect 且第二次成功；两个都拒绝时
      恰好两次 connect，错误为 `ConnectionRefused`、`endpoint` 为最后一个地址；解析失败时没有 connect、
      `endpoint` 为 null。真实 `localhost` 连到宿主监听，写出的字节逐个到达（`net_resolve`）。
- [x] Linux ASan／LSan：5 个程序 × 单文件／项目导出 IR（`net_resolve_programs_export_verified_sanitizer_ir`）
      后编译运行，10 例均无报告（§10）。

两宿主证据（2026-12-20 按 main `8b2ae43a5` 的 CI 回填，见 §10「CI 证据回填」）与启用（已完成）：

- [x] macOS：`resolve_tests` ABI 核对（`ai_canonname` 在 `ai_addr` 之前、EAI 码为正）：`Targeted Tests (macos-15)`（run 50176867538，
      job 154740410280）中 `llvm::runtime::net::resolve::tests::addrinfo_layout_and_eai_codes_match_the_host_headers` 通过。
- [x] macOS：`native_cli net_resolve` 正例与 connectHost（记录 `localhost` 返回的族与顺序）：同一 job `net_resolve` 2 例通过。
      测试只断言 `localhost` 含 127.0.0.1、端口为请求端口，CI 不输出通过用例的程序输出，`localhost` 在 macOS 上返回的族与顺序
      未记录。
- [x] macOS：`native_cli net_resolve_leaks`（`leaks --atExit`，5 程序 × 2 入口，含 100 轮重复解析）：同一 job
      `net_resolve_programs_report_zero_leaks_under_macos_leaks_on_both_entries` 与程序集自检通过。
- [x] Kani `verify_text_primitive_signatures_exhaustive`（合流后标签 49）：main `8b2ae43a5` 上 `F6 Kani (lang-frontend rest)`
      （run 50123017409，job 154549910676）VERIFICATION SUCCESSFUL（`tag < 56`），178／178。
- [x] Ubuntu CI：同一组 `net_resolve*` 与 sanitizer 导出（含 systemd-resolved 是否启用的观察）：`Targeted Tests (ubuntu-26.04)`
      （run 50176867538，job 154740410476）`net_resolve` 2、`net_resolve_faults` 6、`net_resolve_leaks` 程序集自检 1 与
      `conformance::net_resolve::net_resolve_programs_export_verified_sanitizer_ir` 通过。systemd-resolved 是否启用未观察（作业日志
      不含解析器配置）。
- [x] 受控 hosts／假 DNS 的真实路径（候选稿 §5.2 的私有命名空间做法）未入自动测试：CI 是否允许非特权用户
      命名空间未知；分类由垫片确定性覆盖，真实路径只有候选稿 §5.2 的 C 探针记录。2026-12-20 复核：仍未做。SPEC-1045 的
      `net_resolve_timeout_faults` 同样以 `LD_PRELOAD` 垫片让 `getaddrinfo` 变慢，不是假 DNS 的真实路径。
      2026-12-20 补测：不用命名空间，改由 CI 在宿主 hosts 表里放一个受控名字 `koven-ci-multi.test` → {127.0.0.1, 127.0.0.3}
      （Linux 容器用 `--add-host`；macOS 用 sudo 追加 `/etc/hosts`、给 lo0 加 127.0.0.3 别名并刷新缓存，退出时还原），
      走真实 `getaddrinfo`。`net_resolve_hosts::controlled_hosts_resolve_to_the_configured_set_and_connect_on_both_entries`
      （`KOVEN_CONTROLLED_HOSTS=1` 才启用）核对无时限与带时限的 `resolve` 两入口都得到宿主解析器给出的同一组地址与顺序，
      `connectHost` 两种形态连上第一个地址；两宿主通过。`connect_host_splits_the_timeout_across_controlled_addresses_on_both_entries`
      让第一个地址卡住，Linux 两入口都在约 300 ms 后连上第二个地址（SPEC-1044 的平分时限）；macOS 上 backlog 满不会让
      connect 卡住，该例记为跳过（§10）。
- [x] Guide 启用（第 5 步）：Guide v0.94（[v0.94 启用账本](../../archive/migrations/v0.94-enablement.md)），Guide 13 按候选稿 §1–§4 写入，Guide 15 新增 v0.94 启用边界。

## 6. 技术方案与边界

- frontend：`name_resolution/model/net.rs`、`type_checking/{mod,text_primitive}.rs`、Kani 与签名单测。
- codegen：`ssa/model/operation/net.rs`（`NetCall::Resolve` 与 `render_name`）、`ssa/refine/build/scalar_text.rs`、
  `ssa/verify_operation/net.rs`、`ssa/verify_ownership/net.rs`、`llvm/adapter/instruction/net.rs`、
  `llvm/runtime/net.rs` 与新增 `llvm/runtime/net/resolve.rs`。兼容路径不接。
- cli：`standard_sources.rs` 给 net 源加授文本原语。
- std：`koven/net/net.ko`。
- 测试：`lang-frontend/tests/net_frontend_types.rs`；`lang-codegen/src/ssa/net_resolve_operation_tests.rs`、
  `llvm/runtime/net/resolve_tests.rs`、sanitizer 导出 `native_sanitizer_tests/conformance/net_resolve.rs`；
  共用程序集 `lang-codegen/tests/fixtures/net_resolve_programs.rs`；`lang-cli/tests/native_cli/net_resolve.rs`、
  `net_resolve_faults.rs`（仅 Linux，复用 `preload_shim`）、`net_resolve_leaks.rs`（`leaks` 仅 macOS，复用
  `macos_leaks`）。

### 已知边界（E3，不是 NET3 缺陷）

实现中实测：对 `Result<Array<SocketAddr>, NetError>` 或 `Result<TcpStream, NetError>` 的 `when` 表达式
（`return when (r) { is Ok -> … is Err -> … }`）在单文件入口报 `UnsupportedNode`；测试程序改为在辅助函数里用
`?` 取值、外层只对 `Result<Unit, NetError>` 做 `when`。主函数里 `when (r) { … is Err -> println(r.error.description) }`
接 `TcpListener` 的程序同样报 `UnsupportedNode`（与 NET3 无关，用 `report` 辅助函数通过）。用户自写「逐个尝试」
循环的形状按候选稿 §5.3 预计撞 E3 第 3–5 类，`connectHost` 覆盖常见用法；未改编译器。

## 7. 实施计划

1. [x] 第 1 步：探针（`Array<SocketAddr>`、connectHost 标量循环、`netResolve` 签名）→ 结论见 §3.1
2. [x] 第 2 步：`koven.net.resolve`、两宿主偏移与 EAI 常量表、状态码 -12..-16 → 验证：`resolve_tests`、`net_resolve_faults`
3. [x] 第 3 步：`HostNotFound`、输入校验、`SocketAddr.resolve`、状态码映射 → 验证：`net_resolve`、`net_resolve_faults`
4. [x] 第 4 步：`TcpStream.connectHost` → 验证：`net_resolve_faults::connect_host_tries_each_address_once_in_order_on_both_entries`
5. [x] 两宿主证据（macOS、Kani、Ubuntu CI）→ 验证：main `8b2ae43a5` CI（§10「CI 证据回填」）
6. [x] 第 5 步：Guide v0.94 启用，Architecture 同步为 Guide 已启用

## 8. 提交计划

| 顺序 | 提交边界 | 建议提交信息 |
|---|---|---|
| 1 | 第 1–4 步实现与测试 | `feat(net): NET3 主机名解析：SocketAddr.resolve、TcpStream.connectHost (SPEC-1032)` |
| 2 | Spec、索引、依赖图与 Architecture | `docs(spec): SPEC-1032 NET3 主机名解析` |
| 3 | CI 证据回填与 Guide 启用 | `docs: Guide v0.94 启用 NET3 已连接 UDP、区间读写、主机名解析与带 scope 的 IPv6` |

## 9. 未决问题

- ~~Guide 版本号与启用~~：已于 v0.94 启用（2026-12-18 用户「启用并合入」，启用时 main 为 v0.93）。
- 候选稿 §3 只把「只剩带 scope 的地址」列为 `Unsupported`；实现把非 IP 族与地址长度不足的条目同样视为跳过，
  只剩这些条目时同为 `Unsupported`（后两者只在宿主违约或 nsswitch 模块返回非 IP 族时出现）。已解决：Guide v0.94
  写为「带非零 scope 的结果与不可表示条目被跳过，一个也不剩时为 Unsupported」。
- 候选稿 §5.4 的「阻塞」一行（假 DNS 不应答约 1 s 返回 `Other`）只在候选稿 §5.2 的 C 探针上实测，未做 Koven
  自动测试；与超时草案一起处理。

## 10. 验证记录

本机：Linux x86_64，glibc 2.39，无 IPv6，外网 DNS 被沙箱拦截（一律 NXDOMAIN）；分支基于 main `936652a9d`。

| 验收项 / 命令（目标与过滤器） | 结果（实际测试数） | 未运行原因 / 复用证据 |
|---|---|---|
| `cargo test -p lang-codegen --lib net_` | 14 passed（新增 `net_resolve_operation_tests` 3、sanitizer 导出 `net_resolve` 1） | — |
| `cargo test -p lang-codegen --lib resolve` | 10 passed（含 `llvm::runtime::net::resolve::tests::addrinfo_layout_and_eai_codes_match_the_host_headers`） | Linux 头文件核对；macOS 待 CI |
| `cargo test -p lang-cli --test native_cli net_` | 59 passed，7 failed：均为本机无 IPv6 的 `environment blocked:`（`net_ipv6_preflight` 3、`net_stream_ipv6` 2、`net_udp_ipv6` 2）；新增 8 例全过（`net_resolve` 2、`net_resolve_faults` 5、`net_resolve_leaks` 程序集自检 1） | `net_resolve_faults` 共 48 次垫片运行（每例单文件／项目两个入口） |
| `cargo test -p lang-frontend --test net_frontend_types` | 12 passed（新增 2） | — |
| `cargo test -p lang-frontend --lib -- type_checking::tests borrow_result_kernel text_primitive primitive` | 19 passed（含原语绑定表与 `net_primitive_signatures_exchange_only_scalars_and_tokens`） | — |
| Linux ASan／LSan | 5 个程序 × 单文件／项目 = 10 例，ASan 与 LSan 均退出 0、stdout 逐字节等于 expected、stderr 为空；ASan IR 含 191 处 `__asan_report` 检查 | `KOVEN_SANITIZER_NET_RESOLVE_ARTIFACTS=… cargo test -p lang-codegen --lib net_resolve_programs` 导出，按 `check_native_sanitizers.py` 的 `check_clean_llvm` 步骤以 `/opt/llvm21` clang 手动编译运行（同 SPEC-0992） |
| `cargo test -p lang-frontend --lib --no-fail-fast` | 1275 passed，0 failed，15 ignored | — |
| `cargo test -p lang-codegen --lib --no-fail-fast` | 4153 passed，0 failed，76 ignored | — |
| `cargo test -p lang-cli --bins --no-fail-fast` | 100 passed，2 failed：`project::tests` 的 `unreadable_*` 2 例（以 root 运行，环境失败）；`source_identity_tests` 改为断言 net 源取得文本原语授权 | — |
| `cargo test -p lang-cli --test native_cli --no-fail-fast` | 565 passed，7 failed：均为本机无 IPv6 的 `environment blocked:`（同上 7 例） | 在提交 `eee400f65` 上运行 |
| `cargo test -p lang-cli --tests --no-fail-fast -- --skip net_ipv6_preflight` | 903 passed，6 failed，3 例按过滤跳过：失败均为环境失败——`unreadable_*` 2 例（root）、`net_stream_ipv6` 2、`net_udp_ipv6` 2（无 IPv6）；`single_unit_cli` 15 例全过 | 在提交 `697edf99a` 上运行；跳过的是同为无 IPv6 环境失败的 `net_ipv6_preflight` 3 例 |
| `kovenc build` 直接构建共用程序集与垫片程序 | 5 个共用程序输出逐字节等于期望；`RESOLVER`／`CONNECTOR`／`WRITER` 构建通过 | 实现中排查 E3 形状用（§6 已知边界） |
| `cargo fmt --all -- --check`；`cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --all-targets -- -D warnings` | 通过 | — |
| `python3 scripts/check_rust_sizes.py --base 936652a9d`；`git diff --check` | 通过（新增与修改文件均 ≤ 1000 行） | — |
| `python3 scripts/check_docs.py` | 通过 | — |
| Kani `verify_text_primitive_signatures_exhaustive`（合流后标签 49） | 未运行 | 本机无 `cargo kani`；待 CI `F6 Kani (lang-frontend rest)` |
| macOS arm64：`resolve_tests`、`native_cli net_resolve*`、`net_resolve_leaks` | 未运行 | 待 macOS CI |

### CI 证据回填（2026-12-20，文档收尾）

只读 GitHub Actions 记录，不改代码；作业日志按测试名逐条核对。上表「待 CI」「待 macOS CI」两行由此关闭。

| 验收项 / 命令（目标与过滤器） | 结果（实际测试数） | 未运行原因 / 复用证据 |
|---|---|---|
| main `8b2ae43a5`（PR #913 合入）`Targeted Tests (macos-15)` | `resolve::tests::addrinfo_layout_and_eai_codes_match_the_host_headers` 通过；`native_cli net_resolve` 2、`net_resolve_leaks` 2（含 macOS `leaks`）通过；`net_resolve_faults` 只在 Linux 编译 | run 50176867538，job 154740410280，2026-12-17 |
| main `8b2ae43a5` `Targeted Tests (ubuntu-26.04)` | `resolve_tests` 1、`net_resolve` 2、`net_resolve_faults` 6、`net_resolve_leaks` 自检 1、sanitizer 导出 `conformance::net_resolve` 1、`net_resolve_operation_tests` 3 通过 | run 50176867538，job 154740410476，2026-12-17 |
| main `8b2ae43a5` `F6 Kani (lang-frontend rest: 178 harnesses)` | `verify_text_primitive_signatures_exhaustive` VERIFICATION SUCCESSFUL（`tag < 56`，含标签 49）；178／178 | run 50123017409，job 154549910676，2026-12-17 |
| 后续复验：PR #930 头 `81b81476a` | macOS 与 Linux 同组测试再次通过 | run 50562388973，job 156016486124／156016486134，2026-12-20 |
| 受控 hosts／假 DNS 真实路径 | 未运行 | 未入自动测试（§5 末项）；2026-12-20 已补，见下节 |

### 收尾补测（2026-12-20）

完整 CI 在 `docs/socket-line-closeout` 头 `90d38687b` 全部通过（run 50606195944；Linux job 156152684081，
macOS job 156152684049）。

| 验收项 / 命令 | 结果 | 宿主与记录 |
|---|---|---|
| CI 步骤「Controlled hosts resolution (SPEC-1032, Linux)」：`controlled_hosts_resolve_to_the_configured_set_and_connect_on_both_entries` | 通过 | ubuntu-26.04；`getent ahosts` 与 koven 解析顺序均为 [127.0.0.1, 127.0.0.3]，无时限／带时限 `resolve` 与 `connectHost` 两入口一致 |
| 同一步：`connect_host_splits_the_timeout_across_controlled_addresses_on_both_entries` | 通过 | ubuntu-26.04；第一个地址卡住，两入口都在 300 ms 后连上 127.0.0.3 |
| CI 步骤「Controlled hosts resolution (SPEC-1032, macOS)」：同一解析测试 | 通过 | macos-15；`dscacheutil` 与 koven 解析顺序均为 [127.0.0.1, 127.0.0.3] |
| 同一步：平分时限测试 | 跳过 | macos-15 上 backlog 满不让 connect 卡住，测试打印原因后跳过；平分只在 Linux 有实测 |

## 11. 主干双宿主复核

复核 [主干 CI 50457319380 attempt 1](https://github.com/Halckon/Koven/actions/runs/50457319380/attempts/1) 的 `c073a0695` 实际测试日志。
[macOS arm64](https://github.com/Halckon/Koven/actions/runs/50457319380/job/155689690725) 与 [Linux x86_64](https://github.com/Halckon/Koven/actions/runs/50457319380/job/155689690827) 的 `addrinfo_layout_and_eai_codes_match_the_host_headers`、
`net_resolve::` 双入口两项和 `net_resolve_programs_export_verified_sanitizer_ir` 通过。
macOS 的 `net_resolve_leaks` 实测通过。仅有测试名与状态不能还原宿主解析器配置及地址顺序，
受控 hosts 或 DNS 路径亦未据此验收。

[F6 Kani 50457319326](https://github.com/Halckon/Koven/actions/runs/50457319326/job/155688718411) 在同一提交核验了 `verify_text_primitive_signatures_exhaustive`（标签 0–60，展开界 9），该作业 178 项全部通过。

### 本机回环补验

macOS arm64 以 AF_UNSPEC、SOCK_STREAM 和 flags 0 调用 `getaddrinfo`，本次 localhost 先返回
`::1` 再返回 `127.0.0.1`。以 `net_resolve_programs.rs` 的 LOCALHOST 增加逐项输出，两个入口
均为 `[::1]:8080`、`127.0.0.1:8080`，100 轮通过。NUMERIC、CONNECT_HOST 的原语料在两种入口
另有 4 次运行符合各自期望。顺序只描述这台宿主，受控 hosts 和 DNS 路径未覆盖。

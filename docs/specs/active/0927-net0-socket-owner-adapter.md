# SPEC-0927：NET0 socket owner、release token 与平台适配层

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护 `koven.net`、`NetHandle`、socket 原语或平台适配层时 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-P5-NET0` |
| 所属 Phase | 2–5 |
| 语言规范 | [Guide 13 网络 owner 与 koven.net](../../guide/13-program-runtime-standard-library.md#网络-owner-与-kovennet)（v0.77） |
| 批准依据 | 用户 2026-12-11 确认（[v0.77 启用账本](../../archive/migrations/v0.77-enablement.md)），含 IO2 前置依赖裁剪例外 |
| 前置 Spec | 无 |
| 前置 ADR | 无 |
| 关联 ADR | [ADR-0045](../../adr/accepted/0045-thread-entry-contract.md)（内建资源类型与平台策略的先例） |
| 阻塞项 | 无 |
| 影响范围 | `lang-frontend`、`lang-codegen`、`lang-codegen-kernel`、`lang-cli`、`lang-std` |
| 语言语义变更 | 是（Guide v0.77） |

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
  - `netTcpListen(family, octets: Array<UByte>, port): Result<NetHandle, Int>`：socket + 选项 + bind +
    listen；任一步失败时在入口内部关闭描述符，返回状态码。
  - `netLocalAddr(borrow h: NetHandle, inout octets: Array<UByte>): Int`：成功返回端口与族编码，失败返回状态码。
  - `netClose(own h: NetHandle): Int`：消费 token，恰好一次调用宿主 close；不对 EINTR 重试。
- **公开表面**（`koven/net/net.ko`，Koven 源码）：`IpAddr`、`SocketAddr`、`NetErrorKind`、`NetError`、
  `TcpListener`。`TcpListener` 是持有私有 `NetHandle` 字段的 value class；`own fun close()` 按名解构
  `this` 后把 token 交给 `netClose`，再把状态码映射为 `NetError`。用户无法命名 `NetHandle`，
  私有字段不可解构，因此无法伪造或取出 token。
- **平台适配层**：`lang-codegen/src/llvm/runtime/net.rs`（含 Linux/macOS 的 sockaddr 布局、errno 访问与
  errno → 状态码映射）。按 Z3，socket 相关的系统接口只在该模块声明；每个入口写平台无关的合同注释。
- **布局前置**：`NetError.endpoint: SocketAddr?` 需要非泛型 ordinary class 中可空的非泛型 value class
  字段。`unit_plan/runtime_layout.rs` 的顶层 nullable 字段门禁在原有 String、direct owner parameter、
  非泛型 class 之外放行非泛型 value class；可空 enum class 字段仍保持门禁（读取会落到 Compatibility）。
- **标准源写法约束**：`net.ko` 只用今天能走 Refine 的形状（无条件 close、无带活 owner 的 `if` 内
  提前 return、不读 `r.error.field`；借用接收者的 String 字段用拼接而非插值读出）。验收时逐函数确认路由不是 Compatibility。

## 4. 非目标

TCP 连接、accept、读写、半关闭、超时（NET1）；UDP（NET2）；DNS 与 IPv6 scope；把 fd 暴露给用户；
用户 FFI；条件 close、inout 数组形参写元素、提前 return 与载荷字段读取（E2/E3）；Windows。

## 5. 验收标准

- [ ] `native_cli net_listener` 单文件与项目入口一致：bind `127.0.0.1:0` 与 `[::1]:0`、`localAddr` 端口非 0；
      显式 close 返回 Ok；作用域结束自动关闭；关一个留一个；`?` 传播 bind 错误且未发布描述符被关闭。
- [ ] 真实 fd 观察：测试驱动在子进程中统计打开描述符，close 后与作用域结束后计数回到基线。
- [ ] fd 复用对照：关闭 owner A 后新建 owner B 复用同一数字，A 的外壳清理不关闭 B（B 之后仍可 `localAddr`）。
- [ ] 错误路径：重复 bind 同一端口得到 `AddressInUse`；IPv6 在宿主不可用时记录为环境阻塞，不算通过。
- [ ] compile-fail：close 后再用（L0131）、活动借用期间 close（L0135）、用户源码命名 `NetHandle` 或调用
      `netClose`（L0080）、构造 `TcpListener(...)` 或按名解构其私有字段（可见性诊断）。
- [ ] `lang-codegen` verifier 单测：`NetHandle` 操作的所有权效果；drop glue 内核门新增分类，Kani 枚举同步。
- [ ] `net.ko` 全部函数路由为 Refine（插桩或 codegen 单测证明）。
- [ ] Linux：ASan/LSan 下上述程序无报告；macOS arm64：`leaks --atExit` 0 泄漏。两宿主结论分开记录。
- [ ] close/EINTR：Linux glibc 与 macOS 各自记录宿主行为（故障注入与宿主实测分开），不混用结论。
- [ ] Architecture（`ssa-codegen-runtime.md`）与 Guide 覆盖账本同步。

## 6. 技术方案与边界

- frontend：`register_net_names`（仿 `register_concurrent_names`）登记 `NetHandle` 与原语，授权绑定
  `koven/net/net.ko` 的实际 `SourceId`；`NetHandle` 归类为资源。
- codegen：SSA 新增 `NetHandle` 类型（MoveOnly、first-class）与三个操作；refine 的 build/subset 各增一个
  模块；兼容路径不接。
- runtime：`net.rs` 生成 `koven.net.*` 内部 helper，调用宿主 `socket/setsockopt/bind/listen/getsockname/close`。
- std：`koven/net/net.ko` 登记到 `lang-std` 与标准源身份表。

## 7. 实施计划

1. [ ] 前端名称与类型：`NetHandle`、原语、授权源 → 验证：前端单测与 `standard_environments` 快照
2. [x] `net.ko` 值类型（IpAddr、SocketAddr、NetErrorKind、NetError）与 Display，及可空 value class 字段布局 → 验证：`native_cli net_values` 单文件/项目
3. [ ] SSA 类型、操作、verifier、drop glue 内核门 → 验证：codegen 定向单测与 Kani 枚举
4. [ ] runtime 适配层（Linux 先行，macOS 布局同批） → 验证：`native_cli net_listener`
5. [ ] 真实 fd、复用对照、sanitizer → 验证：§5 对应条目
6. [ ] 同步 Spec 验收记录与 Architecture → 验证：`check_docs.py`

## 8. 提交计划

| 顺序 | 提交边界 | 建议提交信息 |
|---|---|---|
| 1 | 前端名称、类型与授权源 | `feat(frontend): koven.net 内建 NetHandle 与授权原语 (SPEC-0927)` |
| 2 | 标准源值类型 | `feat(std): koven.net 地址与错误类型 (SPEC-0927)` |
| 3 | SSA、verifier、runtime 适配层与 native 测试 | `feat(codegen): NetHandle 与 socket 平台适配层 (SPEC-0927)` |

## 9. 未决问题

- 候选条文 §6 三项已按推荐裁定：`IpAddr` 为带 payload 的 enum class；首版无文本解析；backlog 不公开（固定 `SOMAXCONN`）。
- `netTcpListen` 返回 `Result<NetHandle, Int>` 还是 `NetHandle?` 加状态出参，按 Refine 现有准入选择；
  选择不改变公开表面。

## 10. 验证记录

| 验收项 / 命令（目标与过滤器） | 结果（实际测试数） | 未运行原因 / 复用证据 |
|---|---|---|
| `cargo test -p lang-cli --test native_cli net_values` | 3 passed | — |
| `cargo test -p lang-cli --bins standard_sources`／`unit_build::tests` | 16／2 passed | — |
| `cargo test -p lang-std`；`scripts/loan_kernel/phase2_replay` `--test general_standard` | 1／3 passed | — |
| net_values 三个程序逐函数路由 | 全部 Refine | 本地插桩（不提交）观察 |
| 其余验收项 | 未执行 | 实施中 |

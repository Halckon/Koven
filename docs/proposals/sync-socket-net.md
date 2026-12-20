# 同步 Socket 的 Guide 13 候选条文（koven.net，NET0 切片）

> **性质**：非规范候选 · **状态**：§2–§4 已由 Guide v0.79 启用（以 Guide 正文为准），其余未启用；本文之外，NET1–NET3 与每个阻塞调用的超时已另经后续候选稿在 Guide v0.87–v0.99 启用（现行规则见 Guide 13） · **读取时机**：追溯 `koven.net` 启用来由时 · **唯一真源**：本 proposal 正文

本文把《Koven v1 基础同步 Socket》收敛稿（待批准稿，Feick 2026-12-11）里 NET0 需要的部分写成 Guide 13
候选条文，供用户决定是否启用。它不修改现行 Guide，不批准任何 Spec，也不代表 NET1/NET2 已排期。
用户于 2026-12-11 按 §1 建议启用 §2–§4，现行规则见 [Guide 13 网络 owner 与 koven.net](../guide/13-program-runtime-standard-library.md#网络-owner-与-kovennet)；启用时端口改用 `UShort` 表示，与本文 §3 的「0–65535 端口」等价。

## 1. 建议的启用范围

| 部分 | 建议 | 理由 |
|---|---|---|
| §2 资源合同（owner、close、析构） | 随 v0.79 启用 | NET0 的核心；不依赖 E2/E3 待补的条件清理 |
| §3 地址与错误类型 | 随 v0.79 启用 | 纯值类型；TCP/UDP 共用 |
| §4 `TcpListener.bind` / `localAddr` | 随 v0.79 启用 | NET0 用真实 fd 验证释放与复用所需的最小构造入口，不需要对端 |
| TCP 连接、读写、半关闭（NET1）与 UDP（NET2） | 暂不启用 | 收敛稿要求 NET0 通过后再开；NET0 的条件 close 等依赖 E3（见 [NET0 交接清单](#5-与-e2e3-的关系)） |

另需用户单独确认收敛稿 §1 的例外：**只为同步 socket 切片裁剪对 IO2 的前置依赖**，系统调用收口到
[v1 冻结决定 Z3](v1-freeze-decisions.md#z3-runtime-中系统调用的组织l6t1l6b) 要求的单一平台适配层，不开放用户 FFI。

## 2. 候选条文：网络 owner 的资源合同

- `koven.net` 必须显式导入（exact 或 wildcard），不进入全局查找。
- `TcpListener`（及后续启用的 `TcpStream`、`UdpSocket`）是 MoveOnly 资源类型，按[词法作用域析构](../guide/10-ownership-borrowing-drop.md)
  与资源聚合规则清理。不采用最后使用点关闭。用户源码不能构造它们，也拿不到底层描述符。
- `own fun close(): Result<Unit, NetError>`：Ok 与 Err 都消费接收者；之后的使用、再次 close
  在编译期拒绝（L0131）。活动借用期间不得 close（L0135）。close 的结果来自宿主实际关闭；
  失败不交回描述符，也不重试（描述符可能已被复用）。
- 未显式 close 的 owner 在作用域结束时尽力关闭，丢弃错误，不 abort，不打印。
- 字段、可空值、容器中的 owner 沿用现有资源聚合清理；首版不承诺从字段移出后单独取关闭结果。
- 创建失败时尚未发布的描述符由标准库在返回 Err 之前关闭；Err 不携带描述符。

## 3. 候选条文：地址与错误

- `IpAddr` 区分数字 IPv4 与 IPv6，`SocketAddr` 持有 `IpAddr` 与 0–65535 端口。构造只接受数字地址，
  不解析主机名。首版不表示 IPv6 scope；宿主给出带 scope 的地址时报错，不静默丢弃。
- 文本形式：IPv4 点分十进制；IPv6 按 RFC 5952 小写压缩；`SocketAddr` 的 IPv6 端点写作 `[addr]:port`。
  `IpAddr` 与 `SocketAddr` 实现 `Display`、`Equatable`。
- `NetErrorKind` 是独立于 `IoErrorKind` 的 enum；`NetError(kind, operation: String, endpoint: SocketAddr?,
  description: String)` 是普通 MoveOnly class，公开同名只读字段，实现 `Display`。
- NET0 只冻结 bind/close 在两宿主（Linux x86_64 glibc、macOS arm64）上已证实的分类：
  `InvalidInput`、`AddressInUse`、`AddressNotAvailable`、`PermissionDenied`、`Unsupported`、`Other`。
  后续切片按各自证据追加 case；原始 errno 与描述文本不是分支合同。

## 4. 候选条文：最小构造入口

| 公开接口 | 合同 |
|---|---|
| `TcpListener.bind(addr: SocketAddr): Result<TcpListener, NetError>` | 数字地址；端口 0 由宿主分配；IPv6 监听显式设为 v6-only，不依赖宿主默认；失败时不留下描述符 |
| `TcpListener.localAddr(): Result<SocketAddr, NetError>` | 借用接收者；返回宿主实际绑定的地址与端口 |
| `TcpListener.close()` | 见 §2 |

`accept` 与连接、读写、超时语义随 NET1 另行启用。

## 5. 与 E2/E3 的关系

上述条文只要求「直线使用」：创建、借用、显式 close 或作用域结束。条件 close（只在部分分支 close）、
inout 数组形参写元素、带活 owner 的提前 return、读 `r.error.code` 由 E2/E3 补齐，交接清单在项目文件
`koven/reviews/2026-12-11-net0-e2e3-capabilities.md`。收敛稿意义上的「NET0 通过」仍以那些能力落地后
在普通 Unit/Refine 路径上重跑 NET0 用例为准；本 proposal 启用后的实现只覆盖不依赖它们的部分。

## 6. 未决问题

1. `IpAddr` 的形状：带 payload 的 `enum class`（`V4`/`V6`）还是两个 value class 加族标记。倾向前者，
   需对照 Guide 08 enum payload 与 Display 推导确认。
2. IPv6 文本解析是否进入首版（`IpAddr.parse`）；不进入时只提供按分量构造。
3. `TcpListener.bind` 的 backlog 是否公开；倾向固定为宿主 `SOMAXCONN`，不公开。

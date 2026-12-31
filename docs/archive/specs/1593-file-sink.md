# SPEC-1593：文件输出流 `FileSink`

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `File.sink`／`FileSink` 的合同决策、实现分层与验收时 · **唯一真源**：本片范围、决策与实测结果；语义以 Guide 13 为准

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | 2–5 |
| 规范 | [Guide 13 文件输出流](../../guide/13-program-runtime-standard-library.md#文件输出流-filesink)、[Guide 15 v0.106 启用边界](../../guide/15-conformance-and-staging.md#v0106-启用边界)；启用 Guide v0.106 |
| 批准依据 | 2026-12-30 Feick 交付《Koven 文件 I/O 开发交接》（S1），合同按建议值起草，18 项决策随 PR 交用户审查，合入即启用 |
| 依赖 | [SPEC-1592](1592-enum-payload-elvis-and-borrow-binding.md)（交接 F1、F2）、[SPEC-1591](1591-standard-sources-on-demand.md)（file 源随 `koven.io` 按需加载） |
| 影响范围 | `lang-frontend` 内建类型与文件原语；`lang-codegen` SSA 文件调用、校验、drop glue 与文件 runtime；`lang-std` `koven/io/file.ko` |

## 公开表面

| 公开接口 | 合同 |
|---|---|
| `File.sink(path: String, append: Boolean): Result<FileSink, IoError>` | 返回 Ok 前真实打开；`append = false` 创建或截断，`true` 创建或追加 |
| `FileSink.write(text: String)`、`FileSink.writeBytes(bytes: Array<UByte>)` | 共享借用 sink 与实参，写尽全部字节，返回 `Result<Unit, IoError>` |
| `FileSink.flush(): Result<Unit, IoError>` | 无库缓冲，直接成功，不调用宿主 |
| `own FileSink.close(): Result<Unit, IoError>` | 消费 sink，宿主 close 恰好一次 |

## 合同决策

| # | 决策 | 理由 |
|---|---|---|
| D1 | 沿用 §3.6 候选名：`File.sink`、`FileSink`，`append` 为普通 Boolean 形参 | 与 `File` 单例和 kotlinx-io 一致，不引入 Path 类型 |
| D2 | `File.sink` 返回 Ok 前完成真实打开，截断在此刻生效 | 错误及时、首写前截断可见 |
| D3 | 截断 `O_WRONLY｜O_CREAT｜O_TRUNC`，追加 `O_WRONLY｜O_CREAT｜O_APPEND`，均带 `O_CLOEXEC`；新文件 0666 受 umask 约束 | 与 `File.writeBytes` 相同的创建权限；原生追加，不模拟 |
| D4 | 路径末段软链接跟随 | 与便利写入、shell 重定向一致；`writeBytesAt` 的不跟随限制不迁移 |
| D5 | FIFO 允许，阻塞打开，每个 sink 只打开一次 | 同步流；读者收到一次连接的完整内容 |
| D6 | 可写目标都接受，不做类型预检；目录由宿主报 EISDIR → Other | 预检有竞态且会拒绝 `/dev/null` |
| D7 | 写尽：空输入不调用宿主；短写续写；EINTR 重试；零进度 Other；失败保留前缀 | 同 stdout 与便利写入 |
| D8 | 断管返回 Err（Other），进程不因 SIGPIPE 终止；`RLIMIT_FSIZE` 返回 LimitExceeded，不因 SIGXFSZ 终止 | 复用描述符写 helper 的逐次信号屏蔽 |
| D9 | flush 直接成功，不是 fsync | 无库缓冲；同句柄 sync 留到 S4 |
| D10 | `own close`，Ok/Err 都消费；宿主 close 恰好一次，EINTR 不重试 | 描述符数字可能已复用；同 `TcpStream.close` |
| D11 | 未 close 时作用域末尽力关闭，丢弃错误 | 同网络 owner；`exitProcess` 不运行析构 |
| D12 | 新内建释放凭据 `FileHandle`，只在实际加载的 file 源内可命名，与 `NetHandle` 互不通用 | 文件与网络凭据不能混用 |
| D13 | 写方法共享借用接收者 | 宿主维护偏移；`MutableMap<String, FileSink>` 的借用视图可直接写 |
| D14 | 每次 `File.sink` 是独立打开文件描述，sink 绑定打开时的文件 | 宿主 open 语义 |
| D15 | 沿用七个 `IoErrorKind`，按便利文件宿主原因表分类 | 不破坏用户的穷尽 `when` |
| D16 | `operation` 为 `File.sink`、`FileSink.write`、`FileSink.writeBytes`、`FileSink.close`；`path` 独立持有打开时的原路径 | 同 §3.6 |
| D17 | 路径含 NUL 时访问宿主前返回 InvalidInput；空路径交给宿主 | 同便利文件 |
| D18 | 不可跨线程转移，并发写顺序不承诺 | 与网络 owner 相同 |

## 实现

- **前端**：`IntrinsicTypeConstructor::FileHandle`（MoveOnly、非 Transferable，与 `NetHandle` 并列）；名字只在授权的
  `koven/io/file.ko` 内解析。文件原语新增 `fileSinkOpen(String, Int): Long`、`fileAdopt(Long): FileHandle`、
  `fileSinkWrite(FileHandle, Array<UByte>): Int`、`fileClose(FileHandle): Int`；只有 `fileClose` 消费操作数。
- **SSA**：`FileCall::{SinkOpen, Adopt, SinkWrite, Close}`；verifier 要求凭据 loan 是 `FileHandle` 的 shared loan、
  `Close` 按值消费 `FileHandle`。`SsaTypeKind::FileHandle` 为 i64，drop glue 调用 `koven.file.close` 并丢弃结果。
- **runtime**：`koven.file.sink_open` 复用路径复制与带 EINTR 重试的打开；`koven.file.sink_write` 复用描述符 write-all
  helper；`koven.file.close` 恰好一次宿主 close 并分类 errno。
- **标准源**：`FileSink(private val handle: FileHandle, private val path: String)` 是 move-only value class，
  `File.sink` 在 `File` 单例内；file 源随 `koven.io` 按需加载（SPEC-1591）。

## 验收

交接“首批必须通过的行为”与自动化覆盖：

| 场景 | 覆盖 | 位置 |
|---|---|---|
| 含 NUL 的路径 | 两种模式 InvalidInput，`path` 为含 NUL 与后缀的原路径，哨兵不变 | `io_file_sink::nul_paths_*` |
| 立即打开和身份 | 打开后首写前外部观察者看到截断已清空、追加保留；改名并在旧路径重建哨兵后，写入、flush、close 只影响改名后的文件 | `io_file_sink::interactive::sinks_open_immediately_*` |
| 错误必须及时 | 缺父目录 NotFound、循环链接与过长文件名与目录占位 Other、空路径 NotFound；不可写父目录、只读文件、指向只读目标的软链接、只读 FIFO 均 PermissionDenied；失败后标记与除零语句不执行，其他输出文件不变 | `io_file_sink::open_failures_*`、`permission_failures_*`（root 下跳过，本地以非 root 用户实跑） |
| FIFO 单读者 | 截断、追加各一次，唯一读者收到完整 `a\nb\n`，中间 stdout 打印 `mid`，写端按时退出 | `io_file_sink::interactive::a_fifo_sink_*` |
| 独立偏移 | 两个截断写者得 `XYcd!`（同路径、软链接与硬链接各一次），flush 不再截断；重复路径、`./`、软链接、硬链接的追加写者按调用顺序得 `123456` | `io_file_sink::independent_offsets_*` |
| 输出分区 | 列 A、X、A、B，X 不可打开：A 只有表头与第一条，B 哨兵不变；`RLIMIT_FSIZE = 16 KiB` 下首次大写入只留 16384 字节前缀并报 LimitExceeded，B 不被清空，C 不被创建 | `io_file_sink::output_partition_*`、`file_size_limit_*` |
| 线程 | 移入线程闭包报 L0139，作为线程结果报 L0141 | `io_file_sink::file_sinks_cannot_cross_threads` |
| 生命周期 | 立即返回、`?` 提前返回、移入容器、覆盖、正常结束、关闭后同号复用；结束时 `/proc/self/fd` 数量回到起点，复用描述符写到新文件；关闭后使用与重复关闭 L0131，活动借用期间关闭 L0135；`FileHandle`、私有字段、文件原语不可从用户源访问 | `io_file_sink::lifecycle_*`、`file_sink_lifetime_and_privacy_*` |
| 真实失败 | `/dev/full` 写入 Other；读者关闭后写入 Other 且进程继续；runtime 故障注入覆盖短写、EINTR、零进度、ENOSPC、EDQUOT、EFBIG、close 被中断不重试 | `io_file_sink::device_targets_*`、`interactive::writing_to_a_closed_fifo_*`、`lang-codegen` `file_write_classifies_write_errno_before_closing` |

未覆盖：配额（EDQUOT）只在故障注入中验证，本机无配额文件系统；macOS 只由 CI 覆盖；`FileSink` 的 close 失败只在
故障注入中验证（真实宿主难以稳定触发）。

## 本地实测

Linux x86_64，debug `kovenc`，基于 main `5fad120a`（含 SPEC-1592）：

| 项 | 结果 |
|---|---|
| `cargo test -p lang-cli --test native_cli io_file_sink` | 13/13；权限用例另以非 root 用户（uid 65534）运行通过 |
| `cargo test -p lang-cli --test native_cli`（全量） | 1631 通过，12 失败均为本机环境：9 项 IPv6（沙箱无 IPv6），3 项调试器断点（本机 lldb 缺 libpython） |
| `cargo test -p lang-codegen --lib`（含 `file_write_classifies_write_errno_before_closing` 故障注入） | 4599 通过 |
| `cargo test -p lang-frontend --lib` | 1383 通过 |
| 交接 `check_io.py --require-fixed`（单文件、项目） | 通过 |
| valgrind `--leak-check=full`：生命周期、偏移、分区程序 | 0 错误，无泄漏 |
| strace：生命周期程序 | 每个打开的描述符恰好一次 close，覆盖时先开新再关旧，同号复用写到新文件 |

macOS ARM64 交给 PR 的 CI。

## 后续

- 交接 S2–S4：`File.source`／`FileSource` 读流与 stdin 原始字节；元数据与目录创建；同句柄 sync、定位、截断、改名与删除。
- 验收中发现的两个编译器缺口（不限于 `FileSink`，普通 value class 在 main `5fad120a` 上同样复现）：`inout`
  形参函数内对 `requireValue` 借用结果直接调用方法并用 `?`（build 报 UnsupportedNode）；`inout` 形参函数内
  `withValue` 回调捕获形参并调用借用条目的方法（build 报 InvalidModel）。分区测试改用独立的只借用函数写入，
  未在本片修复。

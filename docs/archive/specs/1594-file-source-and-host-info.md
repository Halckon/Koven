# SPEC-1594：文件读取流 `FileSource` 与宿主信息

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核对 `File.source`／`FileSource`、`stdin.readBytes`、标准流信息与 `getenv` 的合同决策、实现分层与验收时 · **唯一真源**：本片范围、决策与实测结果；语义以 Guide 13 为准

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | 2–5 |
| 规范 | [Guide 13 文件读取流](../../guide/13-program-runtime-standard-library.md#文件读取流-filesource-与标准输入原始字节)、[标准流信息与环境变量](../../guide/13-program-runtime-standard-library.md#标准流信息与环境变量)、[Guide 15 v0.107 启用边界](../../guide/15-conformance-and-staging.md#v0107-启用边界)；启用 Guide v0.107 |
| 批准依据 | 2026-12-31 Feick 交付《Koven V1 独立标准库能力开发交接》并要求做其中 File 与 System 能力；首批 IO-S2 + SYS-01，合同按交接候选与建议默认起草，24 项决策随 PR 交用户审查，合入即启用 |
| 依赖 | [SPEC-1593](1593-file-sink.md)（复用 `FileHandle`、`IoError` 分类、一次 close 与析构）、[SPEC-1591](1591-standard-sources-on-demand.md)（按需加载） |
| 影响范围 | `lang-frontend` 文件原语与标准源授权；`lang-codegen` SSA 文件调用、校验与文件 runtime；`lang-cli` 标准源按需加载；`lang-std` `koven/io/{file,stdout,stderr}.ko`、`koven/system/environment.ko` |

## 公开表面

| 公开接口 | 合同 |
|---|---|
| `File.source(path: String): Result<FileSource, IoError>` | 返回 Ok 前只读真实打开，目录在返回前拒绝 |
| `FileSource.read(maxBytes: Int): Result<Array<UByte>?, IoError>` | 共享借用，一次宿主读取，原样交付 1..maxBytes 字节；EOF 为 null |
| `own FileSource.close(): Result<Unit, IoError>` | 消费读流，宿主 close 恰好一次 |
| `stdin.readBytes(maxBytes: Int): Result<Array<UByte>?, IoError>` | 同 `FileSource.read`，读继承的标准输入，可与 readLine 混用 |
| `stdin`／`stdout`／`stderr` 的 `info(): Result<StreamInfo, IoError>` 与 `isTerminal(): Boolean` | 一次 fstat 快照与 isatty；不公开描述符 |
| `enum class StreamKind`、`class StreamInfo(kind, size: Long?, position: Long?, blockSize: Long?)` | 七个 case；可用字段按种类定义，未知为 null |
| `koven.system.getenv(name: String): Result<String?, IoError>` | 不存在 null、空值空 String、非 UTF-8 InvalidEncoding、非法名 InvalidInput |

## 合同决策

| # | 决策 | 理由 |
|---|---|---|
| D1 | 沿用交接候选名 `File.source`、`FileSource`，挂在 `File` 单例，不引入 Path 类型 | 与 `File.sink` 对称 |
| D2 | 返回 Ok 前 `O_RDONLY｜O_CLOEXEC` 真实打开；NUL 路径 InvalidInput 不访问宿主，空路径交给宿主（NotFound） | 同 FileSink D2、D17，错误及时 |
| D3 | 末段软链接跟随；无写者的 FIFO 阻塞打开；字符设备等可读目标都接受 | 同便利读取与 shell 重定向 |
| D4 | 打开后对同一描述符 fstat，目录在返回前关闭并报 Other（「path is a directory」） | Linux 只读打开目录会成功，拖到首读才报 EISDIR 不及时；查同一描述符无竞态 |
| D5 | `read` 返回 `Result<Array<UByte>?, IoError>`，EOF 为 null | EOF 与「读到 0 字节」区分开，与 `stdin.readLine` 的 null 一致 |
| D6 | maxBytes 为负 InvalidInput、为 0 返回空数组，均不访问宿主 | 零长读取无法区分 EOF，不调用宿主才稳定 |
| D7 | 正上限时一次宿主 read，EINTR 重试，短读原样交付，不循环凑满、不拼装全文 | 流式读取的本义；管道与终端需要及时交付 |
| D8 | 单次读取缓冲至多 1 MiB（实现细节，Guide 只承诺可能短读） | 大 maxBytes 不按上限一次分配；普通文件也可能短读 |
| D9 | EOF 之后再读仍询问宿主 | 终端与增长中的文件可在 EOF 后再有数据 |
| D10 | 读错误按便利文件宿主原因表分类，失败不消费读流 | 沿用七个 `IoErrorKind` 与分类表 |
| D11 | `own close` 与析构共享 `FileHandle`：Ok/Err 都消费，宿主 close 恰好一次，EINTR 不重试；析构尽力关闭丢弃错误 | 复用 SPEC-1593 凭据与语义 |
| D12 | `read` 共享借用接收者；每次 `File.source` 是独立打开文件描述，读流绑定打开时的文件 | 宿主维护位置；改名后仍读原文件 |
| D13 | 不提供定位、预读、库缓冲，不可跨线程转移 | 定位留给 S4；与 FileSink 一致 |
| D14 | `stdin.readBytes` 语义同 `FileSource.read`，`operation = "stdin.readBytes"`、`path = null` | stdin 是受控标准流，不交出所有权 |
| D15 | readBytes 与 readLine 都无库缓冲，按调用顺序混用各自只消费返回的字节 | readLine 本就逐字节读，不预读 |
| D16 | 已关闭的标准输入（EBADF）为 Other，不 abort | 同宿主原因表 |
| D17 | 标准流信息挂在 `stdin`／`stdout`／`stderr` 上：`info()` 与 `isTerminal()`，不公开描述符数字、不允许关闭 | 交接要求经受控标准流 API |
| D18 | `StreamKind`：File、Directory、Pipe、Terminal、CharacterDevice、Socket、Other；Terminal 为 isatty 认可的字符设备 | 交接候选分类，终端判定不靠环境变量 |
| D19 | `size` 只对 File 为 `st_size`（总大小，不扣除继承偏移）；`position` 只对 File 为 `lseek(fd, 0, SEEK_CUR)`，失败为 null；`blockSize` 为正 `st_blksize`，否则 null | 交接：继承偏移与总大小不是同一概念，未知值显式为 null，不伪造 0 或固定块大小 |
| D20 | `info` 的 fstat 失败统一为 Other，`operation` 为 `"<流>.info"`；`isTerminal` 任何失败为 false | 标准流 fstat 失败几乎只有 EBADF |
| D21 | `StreamInfo` 是普通 MoveOnly class，构造器公开，字段是查询时快照 | 同 `DirectoryEntry` |
| D22 | `getenv` 为 `koven.system` 顶层函数（同 `exitProcess`），返回 `Result<String?, IoError>` | 复用 IoError，可直接在 `main(): Result<Unit, IoError>` 中用 `?`；不新增错误类型 |
| D23 | 不存在 null、空值空 String；值严格 UTF-8 解码，非法为 InvalidEncoding，不替换字节；名字为空、含 `=` 或 NUL 为 InvalidInput 不访问宿主；`operation = "getenv"`、`path = null` | 交接：区分不存在与空值，明确非法键与非 UTF-8 策略 |
| D24 | 不提供修改环境的接口；`getenv` 放在独立的 `koven/system/environment.ko`，只在用户源引用 `koven.system.getenv`（精确导入、别名导入或限定名）或通配导入 `koven.system` 时加载，并带上 `koven.io`（通配导入因此也会加载 `koven.io`） | 只精确导入 `exitProcess` 的程序不为 `koven.io` 付出加载成本（实测见下） |

## 实现

- **前端**：`FileOperation` 新增六个原语，按既有顺序追加在末尾：`fileSourceOpen(String): Long`、
  `fileSourceRead(FileHandle, Int): Long`、`stdinReadBytes(Int): Long`、`streamInfo(Int): Long`、
  `streamIsTerminal(Int): Int`、`environmentRead(String): Long`。授权：前三个只给 file 源；`streamInfo`／`streamIsTerminal`
  给 file、stdout、stderr 源；`environmentRead` 只给新 environment 源；`fileLoadedSize/Byte`、`fileRelease` 另授权给 stdout、
  stderr、environment 源以解码句柄。新增 `PrimitiveSources.environment` 与 `authorize_environment_source`。
- **SSA**：`FileCall::{SourceOpen, SourceRead, StdinReadBytes, StreamInfo, StreamIsTerminal, EnvironmentRead}`；verifier 要求
  `SourceRead` 的凭据是 `FileHandle` 的 shared loan、上限与流编号为 Koven Int，名字为 shared String loan。
- **runtime**（`llvm/runtime/file/source.rs`）：`koven.file.source_open`（打开 + fstat 拒绝目录，-11）、`koven.file.read_chunk`
  （读流与 stdin 共用，-7 为 EOF）、`koven.stream.info`（32 字节打包：kind、flags、size、position、blockSize）、
  `koven.stream.is_terminal`、`koven.system.getenv`。`st_blksize` 偏移与宽度取自宿主 `libc`。分配失败沿用 Abort。
- **标准源**：`FileSource(private val handle: FileHandle, private val path: String)` 与 `File.source`、`stdin.readBytes` 在
  `koven/io/file.ko`；三条流各自持有私有的信息解码（私有声明不跨文件）；`getenv` 在 `koven/system/environment.ko`。
- **按需加载**：`demand.rs` 新增 environment 判定（`koven . system . getenv` 后不接 `.`，或 `import koven . system . *`），
  带上 `io`；environment 源追加在 big 之后，既有 descriptor 位置不变。

## 验收

交接 §3.3 与 §4 的本机可自动化部分，`cargo test -p lang-cli --test native_cli io_file_source`，单文件与项目两入口：

| 场景 | 覆盖 | 位置 |
|---|---|---|
| 普通、短、空文件；含 NUL 与非法 UTF-8 字节；一字节分块切开多字节字符；maxBytes 为负与 0；EOF 后仍 EOF | 逐字节对照 | `file_source_reads_raw_chunks_*` |
| 目录、缺失、含 NUL、空路径在打开时报错 | Other／NotFound／InvalidInput／NotFound | 同上 |
| 大于单次缓冲与历史整读上限的流（3 MiB + 17），maxBytes 16 MiB | 多块读完，总长与滚动校验和一致，任何一块不超过 1 MiB 读取缓冲 | `file_source_streams_inputs_larger_*` |
| 宿主读取失败（Linux `/proc/self/mem` 的 EIO） | Other、`path` 为原路径，之后仍可关闭 | `file_source_read_failures_*` |
| 非 seekable 读端：FIFO 阻塞到写者，分两次写入得到两次短读，写端关闭后 EOF | `[97 98]`、`[99 100]`、`eof` | `interactive::a_fifo_source_*` |
| 打开后改名并在旧路径重建 | 仍读原文件，新文件不变 | `interactive::a_file_source_keeps_reading_*` |
| 早退、`?` 提前返回、移入容器、覆盖、同路径两个独立位置 | `/proc/self/fd` 回到起点 | `file_source_lifecycle_*` |
| 关闭后使用、重复关闭 L0131，借用中关闭 L0135；私有字段、`FileHandle`、六个新原语与句柄解码原语不可从用户源访问 | 编译期 | `file_source_lifetime_and_privacy_*` |
| stdin：普通文件、管道、空输入三种来源；readLine／readBytes 交替；已关闭 stdin | 结果一致；关闭时 Other | `stdin_bytes_and_lines_interleave_*` |
| 标准流信息：stdin 为偏移 5 的普通文件（size 12、position 5）、stdout 为新文件、管道、`/dev/null`、目录、socketpair、已关闭 | File／Pipe／CharacterDevice／Directory／Socket／Other | `standard_stream_info_*` |
| 伪终端（`TERM` 已移除） | 三条流均 Terminal、isTerminal 为真 | `a_pseudo_terminal_*` |
| getenv：有值、空值、未设置、多字节 UTF-8、`\xff`、空名、`A=B`、含 NUL | `[value]`、`[]`、absent、`[é€]`、InvalidEncoding、3×InvalidInput | `getenv_distinguishes_*` |

按需加载：`standard_packages_are_demanded_by_imports_and_qualified_names` 覆盖 `import koven.system.getenv`、别名导入、限定名、
`koven.system.*`、只导入 `exitProcess`，以及不触发的 `getenvX` 与 `getenv.sub.*`；`standard_dependencies_match_sources` 核对 environment 源只引用 `koven.io`。

## 本地实测

Linux x86_64，debug `kovenc`。全量回归在 FileSink 分支 `cec74238` 上跑，变基到 main `96583d5d2`（合入 #1027，Guide 与编译器源码不变，只多 sha2 升级与一项 FileSink 测试）后复跑 IO 与标准源用例：

| 项 | 结果 |
|---|---|
| `cargo test -p lang-cli --test native_cli io_file_source` | 11/11 |
| `cargo test -p lang-cli --test native_cli io_`（含既有 file、sink、stdin、stdout、stderr、directory、path） | 58/58 |
| `cargo test -p lang-cli --bin kovenc` | 105 通过 |
| valgrind `--leak-check=full`：生命周期程序 | 0 错误，无泄漏 |
| strace：生命周期程序 | 每个 `O_RDONLY｜O_CLOEXEC` 打开恰好一次 close，覆盖时先开新再关旧 |
| `kovenc check` 耗时（debug，三次取最小） | 无 import 0.148→0.144 s；只用 `exitProcess` 0.167→0.136 s；导入 `koven.io.stdout` 0.373→0.394 s |

全量回归与 macOS 结果见 PR；macOS ARM64 只由 CI 覆盖。

## 后续

- IO-S3：元数据与目录创建只出接口与宿主映射论证（[S3 论证](../../proposals/io-s3-metadata-and-directories.md)），未实现。
- IO-S4（同句柄 sync、定位、截断、改名与删除）与 SYS-02（子进程）只记为后续，未开始。
- 不在本片：原始字节的环境变量值、`FileSource` 自身的元信息（归 S3）、读流的定位与缓冲。
- 编译器缺口（用户自定义函数在 FileSink 分支 `cec74238` 上同样复现，与本片无关，交 E2/E3 主线）：`val x = call()? ?: break`（或 `?: return`）在 `call` 返回
  `Result<T?, E>` 且 `T` 为 owner（`String`、`Array<UByte>`）时 build 报 UnsupportedNode；分两步 `val m = call()?` 再
  `val x = m ?: break` 可用。本片测试与示例采用两步写法。

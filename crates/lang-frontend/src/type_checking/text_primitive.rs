//! 标准源专属原语：文本存储、标准流写入（SPEC-0842/0878）、浮点数学（SPEC-0879）、文件读写（SPEC-0926）
//! 与 socket 入口（SPEC-0927）。
//! 公开算法留在可信 Koven 源码中。文件名与调用描述访问器 `text_primitive()` 保持原名：
//! 前者是 F6 形式化工作流的路径触发条件，后者遍布 E3 Refine 的准入判定。
use super::{BuiltinType, ExternalTypeBinding, IntrinsicCallable, TypeEnvironment};
use crate::{name_resolution::ExternalSymbolId, source::SourceId};

/// 封闭的标准源原语；只有宿主授权的对应标准源可发布调用事实。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StandardPrimitiveKind {
    /// 读取已经满足 Int 长度不变量的 UTF-8 字节数。
    ByteLength,
    /// 读取范围内的一个字节，非法索引 Abort。
    ByteAt,
    /// 严格检验字节数组，成功返回 -1，否则返回首错序列的起点。
    Utf8ErrorOffset,
    /// 复制已验证的 UTF-8 字节数组为独立 String。
    CopyBytes,
    /// 复制已验证范围与 scalar 边界的 String 字节区间。
    CopySlice,
    /// Write borrowed UTF-8 bytes to stdout and return the internal status.
    StdoutWrite,
    /// SPEC-0878: write borrowed UTF-8 bytes to stderr and return the internal status.
    StderrWrite,
    /// Write a shared byte array to stdout without decoding.
    StdoutWriteBytes,
    /// Write a shared byte array to stderr without decoding.
    StderrWriteBytes,
    /// SPEC-0879: `koven.math` 的浮点运算，按 `double` 选择 Double 或 Float 位宽。
    Math {
        /// 具体浮点运算。
        operation: MathOperation,
        /// `true` 为 Double，`false` 为 Float。
        double: bool,
    },
    /// SPEC-0926：`koven.io.File` 的宿主文件原语。
    File(FileOperation),
    /// SPEC-0927: `netTcpOpen(high, low, familyPort)`：socket + 选项 + bind + listen；`familyPort` 为
    /// `family << 16 | port`，SPEC-1033（NET3）起为 Long，高 32 位携带 IPv6 scope id
    /// （`scope << 32 | family << 16 | port`，IPv4 与无 scope 的 IPv6 为 0）。返回描述符或负状态码，
    /// 失败时入口内已关闭描述符。
    NetTcpOpen,
    /// SPEC-0927: 把 `NetTcpOpen` 刚返回的非负描述符收为 `NetHandle` token。
    NetAdopt,
    /// SPEC-0927: `netLocalAddr(handle, &raw)`：共享借用 token、独占借用 `Array<UByte>`，一次
    /// getsockname 把完整本端地址写入数组前缀；返回 0 或负状态码，状态与地址数据分开交回。
    /// SPEC-1033（NET3）起前缀为 23 字节，`raw[19..23)` 为网络序 IPv6 scope id（IPv4 为 0）。
    NetLocalAddr,
    /// SPEC-0927: 消费 token，恰好一次调用宿主 close 并返回状态码。
    NetClose,
    /// NET1: `netTcpConnect(high, low, familyPort)`：socket + 流选项 + 阻塞 connect；编码同
    /// `NetTcpOpen`。返回描述符或负状态码，失败时入口内已关闭描述符。
    NetTcpConnect,
    /// NET1: `netAccept(handle)`：共享借用监听 token，阻塞接受一个连接；返回新描述符或负状态码。
    /// 新描述符须立即经 `NetAdopt` 收为独立 token。
    NetAccept,
    /// NET1: `netRead(handle, &raw)`：共享借用流 token、独占借用 `Array<UByte>`，一次 recv 写入数组
    /// 前缀；返回读到的字节数（0 为 EOF，空数组不调用宿主）或负状态码。失败时不写数组。
    NetRead,
    /// NET1: `netWrite(handle, bytes, offset)`：共享借用 token 与数组，一次 send 发送 `offset` 起的
    /// 后缀；返回正的发送字节数或负状态码（零进度报错）。后缀为空时不调用宿主、返回 0。
    NetWrite,
    /// NET1: `netShutdownWrite(handle)`：共享借用 token，只关写方向；返回 0 或负状态码。
    NetShutdownWrite,
    /// NET1: `netPeerAddr(handle, &raw)`：同 `NetLocalAddr` 的数组编码，读对端地址（getpeername）。
    NetPeerAddr,
    /// SPEC-0992（NET2）: `netUdpOpen(high, low, familyPort)`：数据报 socket + 选项 + bind（不 listen、
    /// 不设地址复用）；编码与返回同 `NetTcpOpen`。
    NetUdpOpen,
    /// NET2: `netSendTo(handle, bytes, high, low, familyPort)`：整个数组作为一个数据报发往目标；
    /// token 与数组共享借用，返回发送计数或负状态码。
    NetSendTo,
    /// NET2: `netReceiveFrom(handle, &buffer, &raw)`：取走一个数据报写入 `buffer` 前缀，来源端点按
    /// `NetLocalAddr` 的编码写入 `raw[0..23)`、截断标志写入 `raw[23]`（SPEC-1033 前为 19／`raw[19]`）；
    /// 两个数组都独占借用。
    NetReceiveFrom,
    /// SPEC-1031（NET3）: `netWriteRange(handle, bytes, start, end)`：同 `NetWrite`，只发送半开区间
    /// `bytes[start, end)`；区间越界返回 InvalidInput、空区间返回 0，均不调用宿主。
    NetWriteRange,
    /// NET3: `netReadRange(handle, &buffer, start, end)`：同 `NetRead`，只写 `buffer[start, end)`；
    /// 区间越界返回 InvalidInput、空区间返回 0，均不调用宿主。
    NetReadRange,
    /// NET3: `netSendToRange(handle, bytes, start, end, high, low, familyPort)`：同 `NetSendTo`，把
    /// `bytes[start, end)` 作为一个数据报发出。
    NetSendToRange,
    /// NET3: `netUdpConnect(high, low, familyPort)`：数据报 socket + 选项 + 一次 connect（同时完成本地
    /// 绑定与设定对端）；编码与返回同 `NetTcpOpen`。
    NetUdpConnect,
    /// NET3: `netSend(handle, bytes, start, end)`：已连接数据报 socket 上一次 send，把
    /// `bytes[start, end)` 作为一个数据报发往对端；返回发送计数或负状态码。
    NetSend,
    /// SPEC-1032（NET3）: `netResolve(host, &raw)`：共享借用主机名、独占借用 `Array<UByte>`，一次
    /// getaddrinfo 把去重后的地址按 `NetLocalAddr` 的前 19 字节编码（不含 scope）逐条写入数组（端口位为 0）；返回条数
    /// 或负状态码。不取 token。
    NetResolve,
    /// SPEC-1034（NET3 超时运行时）: `netDeadline(timeoutNanos)`：读单调时钟，返回「现在 + timeout」的
    /// 绝对截止时间（纳秒，饱和加法，负时长按 0）；成功恒非负，时钟读取失败返回负状态码。
    NetDeadline,
    /// SPEC-1034: `netTcpConnectTimed(high, low, familyPort, deadline)`：端点字同 `NetTcpConnect`
    /// （SPEC-1033 合流后为 Long，高 32 位携带 scope）；非阻塞 connect + poll + `SO_ERROR`；截止时间已过或到期返回内部状态 -11（描述符已关闭），成功的描述符已恢复阻塞。
    NetTcpConnectTimed,
    /// SPEC-1034: `netAcceptTimed(handle, deadline)`：等监听器可读后 accept；到期返回 -11，不取走连接。
    NetAcceptTimed,
    /// SPEC-1034: `netReadTimed(handle, &buffer, start, end, deadline)`：区间规则同 `NetReadRange`；
    /// 就绪后一次 `MSG_DONTWAIT` recv，到期返回 -11 且数组不变。
    NetReadTimed,
    /// SPEC-1034: `netWriteTimed(handle, bytes, start, end, deadline)`：区间规则同 `NetWriteRange`；
    /// 就绪后一次 `MSG_DONTWAIT` send，有进度即返回计数，到期且无进度返回 -11。
    NetWriteTimed,
    /// SPEC-1034: `netReceiveFromTimed(handle, &buffer, &raw, deadline)`：同 `NetReceiveFrom`，就绪后
    /// 一次 `MSG_DONTWAIT` recvmsg；到期返回 -11，不取走报文、两个数组不变。
    NetReceiveFromTimed,
    /// SPEC-1044: `netSendToTimed(handle, bytes, start, end, high, low, familyPort, deadline)`：区间与
    /// 端点规则同 `NetSendToRange`（均先于时限）；就绪后一次不阻塞的 sendto，整报语义不变，到期返回 -11
    /// 且未发出报文。
    NetSendToTimed,
    /// SPEC-1044: `netSendTimed(handle, bytes, start, end, deadline)`：区间规则同 `NetSend`；就绪后一次
    /// 不阻塞的 send，整报语义不变，到期返回 -11 且未发出报文。
    NetSendTimed,
    /// SPEC-1045: `netResolveTimed(host, &raw, deadline)`：主机名与数组规则、编码与状态码同
    /// `NetResolve`（输入检查先于时限）；`getaddrinfo` 在后台线程里跑，调用方只等到截止时间，到期返回
    /// -11 且数组不变（后台线程跑完后自行释放）；未结束的放弃查询达到上限时返回 -17，不起线程。
    NetResolveTimed,
}

/// `koven.io.File` 的宿主原语；公开合同见 Guide 13 便利文件读写。
///
/// 读取先由 `Load` 一次读满并交出正 `Long` 句柄（失败为负分类码），再按字节取出后 `Release`；
/// 写入以借用的字节数组创建或截断目标文件。句柄只在授权的 file 源内流转。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FileOperation {
    /// `fileLoad(path, maxBytes)`：成功返回正句柄，失败返回负分类码。
    Load,
    /// `fileLoadedSize(handle)`：已读字节数。
    LoadedSize,
    /// `fileLoadedByte(handle, index)`：越界 Abort。
    LoadedByte,
    /// `fileRelease(handle)`：释放句柄，返回 0。
    Release,
    /// `fileWrite(path, bytes)`：成功返回 0，失败返回负分类码。
    Write,
    /// SPEC-0942：`stdinReadLine(maxBytes)` 读一行（去终止符）到与 `Load` 相同的句柄；
    /// 失败或 EOF 前无字节时返回负码。
    ReadLine,
    /// SPEC-0965：`directoryLoad(path, maxEntries)` 枚举目录到与 `Load` 相同布局的句柄
    /// （打包记录 + 偏移表），失败返回负码。
    DirectoryLoad,
    /// SPEC-0969：`processExit(status)` 立即以 status 结束整个进程，不返回；
    /// 宿主 IO 原语共用本枚举的调用管线，但只授权给 `koven/system/system.ko`。
    ProcessExit,
    /// L6b：`timeMonotonicNanos(unused)` 读取单调时钟纳秒数，只授权给 `koven/time/time.ko`。
    TimeMonotonicNanos,
    /// L6b：`timeWallNanos(unused)` 原子读取系统墙钟自 Unix 纪元起的纳秒数，只授权给 `koven/time/time.ko`。
    TimeWallNanos,
    /// L6b：`timeSleepNanos(nanos)` 按单调时钟睡足至少 `nanos` 纳秒（EINTR 重试），只授权给 `koven/time/time.ko`。
    TimeSleepNanos,
    /// Write borrowed bytes into an existing regular file, within its current length.
    WriteAt,
    /// Synchronize an existing regular file.
    Sync,
    /// Synchronize an existing directory's entries.
    DirectorySync,
    /// SPEC-1593：`fileSinkOpen(path, append)` 以写方式打开（`append` 非零时追加，否则截断），
    /// 返回非负描述符或负分类码；失败时不留下描述符。
    SinkOpen,
    /// SPEC-1593：`fileAdopt(fd)` 把 `SinkOpen` 刚返回的非负描述符收为 `FileHandle`，不做系统调用。
    Adopt,
    /// SPEC-1593：`fileSinkWrite(handle, bytes)` 共享借用凭据与数组，写尽全部字节；返回 0 或负分类码。
    SinkWrite,
    /// SPEC-1593：`fileClose(own handle)` 消费凭据，恰好一次调用宿主 close，返回 0 或负分类码。
    Close,
    /// SPEC-1594：`fileSourceOpen(path)` 以只读方式打开（目录在返回前拒绝），返回非负描述符或负分类码。
    SourceOpen,
    /// SYS-OTHER：`fileReadLink(path)` 读取符号链接的原始目标路径到与 `Load` 同布局的句柄，失败返回负分类码。
    ReadLink,
    /// SPEC-1594：`fileSourceRead(handle, maxBytes)` 共享借用凭据，一次宿主读取（EINTR 重试）到与 `Load`
    /// 相同布局的句柄；EOF 返回 -7，失败返回负分类码。调用方保证 `maxBytes > 0`。
    SourceRead,
    /// STD-B2：`fileSourceReadAt(handle, offset, maxBytes)` 共享借用凭据，使用 pread 在指定偏移读取一次，
    /// 不修改顺序读偏移；EOF 返回 -7，失败返回负分类码。调用方保证 `offset >= 0 && maxBytes > 0`。
    SourceReadAt,
    /// STD-B2：`fileSinkSync(handle)` 共享借用凭据，对同一写描述符调用 fsync（EINTR 重试），返回 0 或负分类码。
    SinkSync,
    /// SPEC-1594：`stdinReadBytes(maxBytes)` 与 `SourceRead` 相同，读取继承的标准输入。
    StdinReadBytes,
    /// SPEC-1594：`streamInfo(stream)` 对标准流（0 stdin、1 stdout、2 stderr）做一次 fstat，打包为同布局句柄。
    StreamInfo,
    /// SPEC-1594：`streamIsTerminal(stream)` 宿主 isatty，返回 1 或 0。
    StreamIsTerminal,
    /// SYS-TERM：`streamTerminalSize(stream)` 宿主 ioctl(TIOCGWINSZ)，成功打包 (rows << 32) | cols，非终端返回 0，失败返回负分类码。
    StreamTerminalSize,
    /// SYS-TERM 第 2 步：`streamRawEnter(stream)` 保存 termios 并进入原始模式，返回正句柄或负状态码。
    StreamRawEnter,
    /// SYS-TERM 第 2 步：`streamRawRestore(stream, saved)` 恢复 termios 并释放保存缓冲，返回 0 或负状态码。
    StreamRawRestore,
    /// SPEC-1597：`streamWaitReadable(stream)` 对继承的标准流 poll(POLLIN) 直到可读、挂断或错误；
    /// 返回 0，poll 失败返回负分类码。只授权给 file 源。
    StreamWaitReadable,
    /// SPEC-1594：`environmentRead(name)` 读取环境变量值到同布局句柄；不存在返回 -7。只授权给 environment 源。
    EnvironmentRead,
    /// SPEC-1595：`fileMetadata(path, follow)` 对路径做一次 stat（follow 为 0 时不跟随末段链接），
    /// 打包到同布局句柄；失败返回负分类码。
    Metadata,
    /// SPEC-1595：`fileHandleMetadata(handle)` 共享借用凭据，对同一描述符 fstat，打包到同布局句柄。
    HandleMetadata,
    /// SPEC-1595：`directoryCreate(path, all)` 单级或逐级创建目录，返回 0 或负分类码。
    DirectoryCreate,
    /// SPEC-1600：`processInvocationName(unused)` 复制原始 argv[0] 到与 `Load` 相同布局的句柄；
    /// 不存在返回 -7。只有它要求 native 入口记录宿主 argc／argv。只授权给 environment 源。
    ProcessInvocationName,
    /// SPEC-1600：`processCurrentDirectory(unused)` 以 getcwd 读取当前工作目录到同布局句柄，
    /// 失败返回负分类码；不要求记录 argc／argv。只授权给 environment 源。
    ProcessCurrentDirectory,
    /// STD-B1：`fileRemove(path)` 调用宿主 unlink，返回 0 或负分类码。
    Remove,
    /// STD-B1：`fileRename(from, to, replace)` 原子重命名（replace 为 0 时拒绝覆盖），返回 0 或负分类码。
    Rename,
    /// STD-B1：`fileCreate(path)` 以 O_CREAT | O_EXCL | O_WRONLY 独占新建文件，返回非负描述符或负分类码。
    Create,
    /// SYS-OTHER：`fileCreateSymbolicLink(target, linkPath)` 调用 POSIX `symlink`，返回 0 或负分类码。
    CreateSymbolicLink,
    /// SYS-PROC：`processStatus(argc, packed)` 以 posix_spawnp + waitpid 运行子进程（继承标准流），
    /// 返回 0..255 退出码、`1024 + sig` 信号码或负分类码。只授权给 environment 源。
    ProcessStatus,
    /// SYS-PROC：`processOutput(argc, packed, maxBytes)` 以 posix_spawnp + poll 双管道捕获
    /// stdout/stderr 到同布局句柄（12 字节头 + stdout + stderr），总字节超过 maxBytes 返回 -4。
    /// 只授权给 environment 源。
    ProcessOutput,
    /// SYS-PROC 第 3 步：`processStatusWith(packed)` 支持可选 cwd 与 env。
    ProcessStatusWith,
    /// SYS-PROC 第 3 步：`processOutputWith(packed, maxBytes)` 支持可选 cwd 与 env 并捕获输出。
    ProcessOutputWith,
    /// STD-MAP：`fileMappingOpen(path)` 以只读 `PROT_READ | MAP_PRIVATE` 打开并映射普通文件。
    MappingOpen,
    /// STD-MAP：`fileMappingSize(slot)` 返回映射文件字节数。
    MappingSize,
    /// STD-MAP：`fileMappingReadSlice(slot, offset, count)` 有界复制一段映射字节到同布局句柄。
    MappingReadSlice,
    /// STD-MAP：`fileMappingClose(slot)` 解除映射并释放控制块。
    MappingClose,
}

impl FileOperation {
    /// 全部操作，按原语注册顺序。
    pub const ALL: [Self; 48] = [
        Self::Load,
        Self::LoadedSize,
        Self::LoadedByte,
        Self::Release,
        Self::Write,
        Self::ReadLine,
        Self::DirectoryLoad,
        Self::ProcessExit,
        Self::TimeMonotonicNanos,
        Self::TimeWallNanos,
        Self::TimeSleepNanos,
        Self::WriteAt,
        Self::Sync,
        Self::DirectorySync,
        Self::SinkOpen,
        Self::Adopt,
        Self::SinkWrite,
        Self::Close,
        Self::SourceOpen,
        Self::ReadLink,
        Self::SourceRead,
        Self::StdinReadBytes,
        Self::StreamInfo,
        Self::StreamIsTerminal,
        Self::StreamTerminalSize,
        Self::StreamRawEnter,
        Self::StreamRawRestore,
        Self::StreamWaitReadable,
        Self::EnvironmentRead,
        Self::Metadata,
        Self::HandleMetadata,
        Self::DirectoryCreate,
        Self::ProcessInvocationName,
        Self::ProcessCurrentDirectory,
        Self::SourceReadAt,
        Self::SinkSync,
        Self::Remove,
        Self::Rename,
        Self::Create,
        Self::ProcessStatus,
        Self::ProcessOutput,
        Self::MappingOpen,
        Self::MappingSize,
        Self::MappingReadSlice,
        Self::MappingClose,
        Self::ProcessStatusWith,
        Self::ProcessOutputWith,
        Self::CreateSymbolicLink,
    ];

    /// 宿主原语名；只在授权的对应标准源内可调用。
    pub(crate) const fn primitive_name(self) -> &'static str {
        match self {
            Self::Load => "fileLoad",
            Self::LoadedSize => "fileLoadedSize",
            Self::LoadedByte => "fileLoadedByte",
            Self::Release => "fileRelease",
            Self::Write => "fileWrite",
            Self::ReadLine => "stdinReadLine",
            Self::DirectoryLoad => "directoryLoad",
            Self::ProcessExit => "processExit",
            Self::TimeMonotonicNanos => "timeMonotonicNanos",
            Self::TimeWallNanos => "timeWallNanos",
            Self::TimeSleepNanos => "timeSleepNanos",
            Self::WriteAt => "fileWriteAt",
            Self::Sync => "fileSync",
            Self::DirectorySync => "directorySync",
            Self::SinkOpen => "fileSinkOpen",
            Self::Adopt => "fileAdopt",
            Self::SinkWrite => "fileSinkWrite",
            Self::Close => "fileClose",
            Self::SourceOpen => "fileSourceOpen",
            Self::ReadLink => "fileReadLink",
            Self::SourceRead => "fileSourceRead",
            Self::SourceReadAt => "fileSourceReadAt",
            Self::SinkSync => "fileSinkSync",
            Self::StdinReadBytes => "stdinReadBytes",
            Self::StreamInfo => "streamInfo",
            Self::StreamIsTerminal => "streamIsTerminal",
            Self::StreamTerminalSize => "streamTerminalSize",
            Self::StreamRawEnter => "streamRawEnter",
            Self::StreamRawRestore => "streamRawRestore",
            Self::StreamWaitReadable => "streamWaitReadable",
            Self::EnvironmentRead => "environmentRead",
            Self::Metadata => "fileMetadata",
            Self::HandleMetadata => "fileHandleMetadata",
            Self::DirectoryCreate => "directoryCreate",
            Self::ProcessInvocationName => "processInvocationName",
            Self::ProcessCurrentDirectory => "processCurrentDirectory",
            Self::Remove => "fileRemove",
            Self::Rename => "fileRename",
            Self::Create => "fileCreate",
            Self::CreateSymbolicLink => "fileCreateSymbolicLink",
            Self::ProcessStatus => "processStatus",
            Self::ProcessOutput => "processOutput",
            Self::ProcessStatusWith => "processStatusWith",
            Self::ProcessOutputWith => "processOutputWith",
            Self::MappingOpen => "fileMappingOpen",
            Self::MappingSize => "fileMappingSize",
            Self::MappingReadSlice => "fileMappingReadSlice",
            Self::MappingClose => "fileMappingClose",
        }
    }
}

/// `koven.math` 浮点原语的运算；语义见 Guide 13 基础数学。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MathOperation {
    /// 清除符号位。
    Abs,
    /// IEEE 754 正确舍入开方。
    Sqrt,
    /// 向负无穷取整。
    Floor,
    /// 向正无穷取整。
    Ceil,
    /// 取最近整数，恰在中间时取偶数。
    RoundHalfEven,
    /// NaN 传播、`-0.0 < 0.0` 的较小值。
    Minimum,
    /// NaN 传播、`-0.0 < 0.0` 的较大值。
    Maximum,
    /// SPEC-0974：C11 附录 F `pow`，同位宽二元运算。
    Pow,
}

impl MathOperation {
    /// 全部运算，按原语注册顺序。
    pub const ALL: [Self; 8] = [
        Self::Abs,
        Self::Sqrt,
        Self::Floor,
        Self::Ceil,
        Self::RoundHalfEven,
        Self::Minimum,
        Self::Maximum,
        Self::Pow,
    ];

    /// `min`/`max`/`pow` 取两个同位宽操作数，其余为一元运算。
    pub const fn is_binary(self) -> bool {
        matches!(self, Self::Minimum | Self::Maximum | Self::Pow)
    }

    /// 宿主原语名，例如 `mathDoubleSqrt`；只在授权的 math 源内可调用。
    pub(crate) const fn primitive_name(self, double: bool) -> &'static str {
        match (self, double) {
            (Self::Abs, true) => "mathDoubleAbs",
            (Self::Abs, false) => "mathFloatAbs",
            (Self::Sqrt, true) => "mathDoubleSqrt",
            (Self::Sqrt, false) => "mathFloatSqrt",
            (Self::Floor, true) => "mathDoubleFloor",
            (Self::Floor, false) => "mathFloatFloor",
            (Self::Ceil, true) => "mathDoubleCeil",
            (Self::Ceil, false) => "mathFloatCeil",
            (Self::RoundHalfEven, true) => "mathDoubleRound",
            (Self::RoundHalfEven, false) => "mathFloatRound",
            (Self::Minimum, true) => "mathDoubleMin",
            (Self::Minimum, false) => "mathFloatMin",
            (Self::Maximum, true) => "mathDoubleMax",
            (Self::Maximum, false) => "mathFloatMax",
            (Self::Pow, true) => "mathDoublePow",
            (Self::Pow, false) => "mathFloatPow",
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum PrimitiveOperandType {
    Builtin(BuiltinType),
    Bytes,
    /// SPEC-0927 的 release token。
    NetHandle,
    /// SPEC-1593 的文件 release token。
    FileHandle,
}

impl StandardPrimitiveKind {
    pub(crate) fn signature(self) -> (&'static [PrimitiveOperandType], PrimitiveOperandType) {
        use BuiltinType::{Double, Float, Int, Long, String, UByte};
        use PrimitiveOperandType::{Builtin as B, Bytes, FileHandle, NetHandle};
        match self {
            Self::Math {
                operation,
                double: true,
            } if operation.is_binary() => (&[B(Double), B(Double)], B(Double)),
            Self::Math { double: true, .. } => (&[B(Double)], B(Double)),
            Self::Math { operation, .. } if operation.is_binary() => {
                (&[B(Float), B(Float)], B(Float))
            }
            Self::Math { .. } => (&[B(Float)], B(Float)),
            // 句柄是宿主指针，放在 Long 中；Koven Int 只有 32 位。
            Self::File(FileOperation::Load | FileOperation::DirectoryLoad) => {
                (&[B(String), B(Int)], B(Long))
            }
            Self::File(FileOperation::LoadedSize | FileOperation::Release) => (&[B(Long)], B(Int)),
            Self::File(FileOperation::LoadedByte) => (&[B(Long), B(Int)], B(UByte)),
            Self::File(FileOperation::Write) => (&[B(String), Bytes], B(Int)),
            Self::File(FileOperation::WriteAt) => (&[B(String), B(Long), Bytes], B(Int)),
            Self::File(FileOperation::Sync | FileOperation::DirectorySync) => {
                (&[B(String)], B(Int))
            }
            Self::File(FileOperation::ReadLine) => (&[B(Int)], B(Long)),
            // 名义结果 Int 从不产生；`exitProcess` 在 Koven 侧把调用接到 `Nothing`。
            Self::File(FileOperation::ProcessExit) => (&[B(Int)], B(Int)),
            Self::File(FileOperation::TimeMonotonicNanos | FileOperation::TimeWallNanos) => {
                (&[B(Int)], B(Long))
            }
            Self::File(FileOperation::TimeSleepNanos) => (&[B(Long)], B(Int)),
            Self::File(FileOperation::SinkOpen) => (&[B(String), B(Int)], B(Long)),
            Self::File(FileOperation::Adopt) => (&[B(Long)], FileHandle),
            Self::File(FileOperation::SinkWrite) => (&[FileHandle, Bytes], B(Int)),
            Self::File(FileOperation::Close) => (&[FileHandle], B(Int)),
            Self::File(
                FileOperation::SourceOpen
                | FileOperation::ReadLink
                | FileOperation::EnvironmentRead,
            ) => (&[B(String)], B(Long)),
            Self::File(FileOperation::SourceRead) => (&[FileHandle, B(Int)], B(Long)),
            Self::File(FileOperation::SourceReadAt) => (&[FileHandle, B(Long), B(Int)], B(Long)),
            Self::File(FileOperation::SinkSync) => (&[FileHandle], B(Int)),
            Self::File(
                FileOperation::StdinReadBytes
                | FileOperation::StreamInfo
                | FileOperation::StreamTerminalSize
                | FileOperation::StreamRawEnter
                | FileOperation::ProcessInvocationName
                | FileOperation::ProcessCurrentDirectory,
            ) => (&[B(Int)], B(Long)),
            Self::File(FileOperation::StreamIsTerminal | FileOperation::StreamWaitReadable) => {
                (&[B(Int)], B(Int))
            }
            Self::File(FileOperation::StreamRawRestore) => (&[B(Int), B(Long)], B(Int)),
            Self::File(FileOperation::Metadata) => (&[B(String), B(Int)], B(Long)),
            Self::File(FileOperation::HandleMetadata) => (&[FileHandle], B(Long)),
            Self::File(FileOperation::DirectoryCreate) => (&[B(String), B(Int)], B(Int)),
            Self::File(FileOperation::Remove) => (&[B(String)], B(Int)),
            Self::File(FileOperation::Rename) => (&[B(String), B(String), B(Int)], B(Int)),
            Self::File(FileOperation::Create) => (&[B(String)], B(Long)),
            Self::File(FileOperation::CreateSymbolicLink) => (&[B(String), B(String)], B(Int)),
            Self::File(FileOperation::ProcessStatus) => (&[B(Int), Bytes], B(Int)),
            Self::File(FileOperation::ProcessOutput) => (&[B(Int), Bytes, B(Int)], B(Long)),
            Self::File(FileOperation::ProcessStatusWith) => (&[Bytes], B(Int)),
            Self::File(FileOperation::ProcessOutputWith) => (&[Bytes, B(Int)], B(Long)),
            Self::File(FileOperation::MappingOpen) => (&[B(String)], B(Long)),
            Self::File(FileOperation::MappingSize) => (&[B(Long)], B(Long)),
            Self::File(FileOperation::MappingReadSlice) => (&[B(Long), B(Long), B(Int)], B(Long)),
            Self::File(FileOperation::MappingClose) => (&[B(Long)], B(Int)),
            Self::ByteLength | Self::StdoutWrite | Self::StderrWrite => (&[B(String)], B(Int)),
            Self::ByteAt => (&[B(String), B(Int)], B(UByte)),
            Self::Utf8ErrorOffset | Self::StdoutWriteBytes | Self::StderrWriteBytes => {
                (&[Bytes], B(Int))
            }
            Self::CopyBytes => (&[Bytes], B(String)),
            Self::CopySlice => (&[B(String), B(Int), B(Int)], B(String)),
            Self::NetTcpOpen => (&[B(Long), B(Long), B(Long)], B(Long)),
            Self::NetAdopt => (&[B(Long)], NetHandle),
            Self::NetLocalAddr => (&[NetHandle, Bytes], B(Int)),
            Self::NetClose => (&[NetHandle], B(Int)),
            Self::NetTcpConnect => (&[B(Long), B(Long), B(Long)], B(Long)),
            Self::NetAccept => (&[NetHandle], B(Long)),
            Self::NetRead => (&[NetHandle, Bytes], B(Long)),
            Self::NetWrite => (&[NetHandle, Bytes, B(Int)], B(Long)),
            Self::NetShutdownWrite => (&[NetHandle], B(Int)),
            Self::NetPeerAddr => (&[NetHandle, Bytes], B(Int)),
            Self::NetUdpOpen => (&[B(Long), B(Long), B(Long)], B(Long)),
            Self::NetSendTo => (&[NetHandle, Bytes, B(Long), B(Long), B(Long)], B(Long)),
            Self::NetReceiveFrom => (&[NetHandle, Bytes, Bytes], B(Long)),
            Self::NetWriteRange | Self::NetReadRange | Self::NetSend => {
                (&[NetHandle, Bytes, B(Int), B(Int)], B(Long))
            }
            Self::NetSendToRange => (
                &[NetHandle, Bytes, B(Int), B(Int), B(Long), B(Long), B(Long)],
                B(Long),
            ),
            Self::NetUdpConnect => (&[B(Long), B(Long), B(Long)], B(Long)),
            Self::NetResolve => (&[B(String), Bytes], B(Long)),
            Self::NetResolveTimed => (&[B(String), Bytes, B(Long)], B(Long)),
            Self::NetDeadline => (&[B(Long)], B(Long)),
            Self::NetTcpConnectTimed => (&[B(Long), B(Long), B(Long), B(Long)], B(Long)),
            Self::NetAcceptTimed => (&[NetHandle, B(Long)], B(Long)),
            Self::NetReadTimed | Self::NetWriteTimed | Self::NetSendTimed => {
                (&[NetHandle, Bytes, B(Int), B(Int), B(Long)], B(Long))
            }
            Self::NetSendToTimed => (
                &[
                    NetHandle,
                    Bytes,
                    B(Int),
                    B(Int),
                    B(Long),
                    B(Long),
                    B(Long),
                    B(Long),
                ],
                B(Long),
            ),
            Self::NetReceiveFromTimed => (&[NetHandle, Bytes, Bytes, B(Long)], B(Long)),
        }
    }

    /// 只有 `NetClose` 与 `fileClose` 消费其 token 形参；其余原语形参全部是共享借用。
    pub(crate) const fn consumes_operands(self) -> bool {
        matches!(self, Self::NetClose | Self::File(FileOperation::Close))
    }

    /// 第 `index` 个形参是否独占借用（`inout`）；只有地址查询、`NetRead`／`NetReadRange`／`NetReadTimed`
    /// 与 NET3 `NetResolve`／SPEC-1045 `NetResolveTimed` 的数组是，以及 `NetReceiveFrom`／`NetReceiveFromTimed` 的调用方数组（下标 1）
    /// 与地址数组（下标 2）。
    pub(crate) const fn exclusive_operand(self, index: usize) -> bool {
        match self {
            Self::NetLocalAddr
            | Self::NetPeerAddr
            | Self::NetRead
            | Self::NetReadRange
            | Self::NetResolve
            | Self::NetResolveTimed
            | Self::NetReadTimed => index == 1,
            Self::NetReceiveFrom | Self::NetReceiveFromTimed => index == 1 || index == 2,
            _ => false,
        }
    }

    pub(crate) fn is_authorized_source(
        self,
        environment: &TypeEnvironment,
        source: SourceId,
    ) -> bool {
        match self {
            Self::StdoutWrite | Self::StdoutWriteBytes => {
                environment.primitive_sources.stdout == Some(source)
            }
            Self::StderrWrite | Self::StderrWriteBytes => {
                environment.primitive_sources.stderr == Some(source)
            }
            Self::Math { .. } => environment.primitive_sources.math == Some(source),
            Self::File(FileOperation::ProcessExit) => {
                environment.primitive_sources.system == Some(source)
            }
            Self::File(
                FileOperation::TimeMonotonicNanos
                | FileOperation::TimeWallNanos
                | FileOperation::TimeSleepNanos,
            ) => environment.primitive_sources.time == Some(source),
            // SPEC-1594：环境变量（及 SPEC-1600 进程调用名与工作目录）只授权给 environment 源；标准流信息还授权给 stdout、stderr 源；
            // 已读句柄的只读访问与释放另授权给这三份源，用于解码上述原语交出的句柄。
            Self::File(
                FileOperation::EnvironmentRead
                | FileOperation::ProcessInvocationName
                | FileOperation::ProcessCurrentDirectory
                | FileOperation::ProcessStatus
                | FileOperation::ProcessOutput
                | FileOperation::ProcessStatusWith
                | FileOperation::ProcessOutputWith,
            ) => environment.primitive_sources.environment == Some(source),
            Self::File(
                FileOperation::StreamInfo
                | FileOperation::StreamIsTerminal
                | FileOperation::StreamTerminalSize,
            ) => {
                let sources = environment.primitive_sources;
                [sources.file, sources.stdout, sources.stderr].contains(&Some(source))
            }
            Self::File(
                FileOperation::LoadedSize | FileOperation::LoadedByte | FileOperation::Release,
            ) => {
                let sources = environment.primitive_sources;
                [
                    sources.file,
                    sources.stdout,
                    sources.stderr,
                    sources.environment,
                ]
                .contains(&Some(source))
            }
            Self::File(_) => environment.primitive_sources.file == Some(source),
            Self::NetTcpOpen
            | Self::NetAdopt
            | Self::NetLocalAddr
            | Self::NetClose
            | Self::NetTcpConnect
            | Self::NetAccept
            | Self::NetRead
            | Self::NetWrite
            | Self::NetShutdownWrite
            | Self::NetPeerAddr
            | Self::NetUdpOpen
            | Self::NetSendTo
            | Self::NetReceiveFrom
            | Self::NetWriteRange
            | Self::NetReadRange
            | Self::NetSendToRange
            | Self::NetUdpConnect
            | Self::NetSend
            | Self::NetResolve
            | Self::NetDeadline
            | Self::NetTcpConnectTimed
            | Self::NetAcceptTimed
            | Self::NetReadTimed
            | Self::NetWriteTimed
            | Self::NetReceiveFromTimed
            | Self::NetSendToTimed
            | Self::NetSendTimed
            | Self::NetResolveTimed => environment.primitive_sources.net == Some(source),
            _ => environment.is_authorized_text_source(source),
        }
    }
}

impl TypeEnvironment {
    pub(crate) fn text_primitive_kind(
        &self,
        external: ExternalSymbolId,
    ) -> Option<StandardPrimitiveKind> {
        match self.binding(external) {
            Some(ExternalTypeBinding::IntrinsicCallable(IntrinsicCallable::Primitive(kind))) => {
                Some(*kind)
            }
            _ => None,
        }
    }
}

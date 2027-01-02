//! SPEC-0926：`koven.io.File` 宿主原语在 SSA 中的操作数形态。
//!
//! `L` 是借用（refine 阶段为 slot，SSA 为 `LoanId`），`V` 是标量值。路径与写入字节
//! 只以 shared loan 读取；句柄是 Koven `Long`，上限与索引是 Koven `Int`。SPEC-1593 的
//! `FileHandle` 只由 `Adopt` 产出、由 `Close` 按值消费，`SinkWrite` 与 SPEC-1594 的 `SourceRead`
//! 以 shared loan 借用它。

/// 一次文件原语调用；每种形态对应 `koven/io/file.ko` 的一个宿主原语。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FileCall<L, V> {
    /// `fileLoad(path, maxBytes)`：读满后返回正句柄，失败返回负分类码。
    Load {
        path: L,
        limit: V,
    },
    /// `fileLoadedSize(handle)`：已读字节数。
    LoadedSize {
        handle: V,
    },
    /// `fileLoadedByte(handle, index)`：读取一个字节，越界 Abort。
    LoadedByte {
        handle: V,
        index: V,
    },
    /// `fileRelease(handle)`：释放句柄，返回 0。
    Release {
        handle: V,
    },
    /// `fileWrite(path, bytes)`：创建或截断后写满，返回 0 或负分类码。
    Write {
        path: L,
        bytes: L,
    },
    WriteAt {
        path: L,
        offset: V,
        bytes: L,
    },
    Sync {
        path: L,
    },
    DirectorySync {
        path: L,
    },
    /// SPEC-0942：`stdinReadLine(maxBytes)`：读一行到与 `Load` 相同的句柄，或返回负码。
    ReadLine {
        limit: V,
    },
    /// SPEC-0965：`directoryLoad(path, maxEntries)`：枚举目录到与 `Load` 相同布局的句柄，或返回负码。
    DirectoryLoad {
        path: L,
        limit: V,
    },
    /// SPEC-0969：`processExit(status)`：立即结束整个进程，不返回（名义结果为 Int）。
    ProcessExit {
        status: V,
    },
    /// L6b：`timeMonotonicNanos(unused)`：单调时钟纳秒数（Long）。
    TimeMonotonicNanos {
        unused: V,
    },
    /// L6b：`timeWallNanos(unused)`：墙钟自 Unix 纪元起的纳秒数（Long）。
    TimeWallNanos {
        unused: V,
    },
    /// L6b：`timeSleepNanos(nanos)`：按单调时钟睡足至少 `nanos` 纳秒（EINTR 重试），返回 0。
    TimeSleepNanos {
        nanos: V,
    },
    /// SPEC-1593：`fileSinkOpen(path, append)`：打开写入目标，返回描述符或负分类码（Long）。
    SinkOpen {
        path: L,
        append: V,
    },
    /// SPEC-1593：`fileAdopt(fd)`：把非负描述符包装为 `FileHandle`，不做系统调用。
    Adopt {
        descriptor: V,
    },
    /// SPEC-1593：`fileSinkWrite(handle, bytes)`：借用凭据与数组写尽全部字节，返回 0 或负分类码。
    SinkWrite {
        handle: L,
        bytes: L,
    },
    /// SPEC-1593：`fileClose(own handle)`：消费凭据，宿主 close 一次，返回 0 或负分类码。
    Close {
        handle: V,
    },
    /// SPEC-1594：`fileSourceOpen(path)`：只读打开并拒绝目录，返回描述符或负分类码（Long）。
    SourceOpen {
        path: L,
    },
    /// SYS-OTHER：`fileReadLink(path)`：读取符号链接原始目标到同布局句柄，失败返回负分类码。
    ReadLink {
        path: L,
    },
    /// SPEC-1594：`fileSourceRead(handle, maxBytes)`：借用凭据读一次到同布局句柄，EOF 为 -7。
    SourceRead {
        handle: L,
        limit: V,
    },
    /// STD-B2：`fileSourceReadAt(handle, offset, maxBytes)`：借用凭据在指定偏移 pread 一次，不改顺序偏移。
    SourceReadAt {
        handle: L,
        offset: V,
        limit: V,
    },
    /// STD-B2：`fileSinkSync(handle)`：借用凭据对同一描述符 fsync，返回 0 或负分类码。
    SinkSync {
        handle: L,
    },
    /// SPEC-1594：`stdinReadBytes(maxBytes)`：读一次标准输入到同布局句柄，EOF 为 -7。
    StdinReadBytes {
        limit: V,
    },
    /// SPEC-1594：`streamInfo(stream)`：标准流 fstat 快照，打包到同布局句柄或返回负分类码。
    StreamInfo {
        stream: V,
    },
    /// SPEC-1594：`streamIsTerminal(stream)`：宿主 isatty，返回 1 或 0。
    StreamIsTerminal {
        stream: V,
    },
    /// SYS-TERM：`streamTerminalSize(stream)`：宿主 ioctl(TIOCGWINSZ)，返回打包尺寸、0 或负分类码。
    StreamTerminalSize {
        stream: V,
    },
    /// SYS-TERM 第 2 步：`streamRawEnter(stream)`：保存 termios 并切换原始模式，返回正句柄或负状态码。
    StreamRawEnter {
        stream: V,
    },
    /// SYS-TERM 第 2 步：`streamRawRestore(stream, saved)`：恢复 termios 并释放保存缓冲，返回 0 或负状态码。
    StreamRawRestore {
        stream: V,
        saved: V,
    },
    /// SPEC-1597：`streamWaitReadable(stream)`：poll(POLLIN) 直到可读、挂断或错误；返回 0 或负分类码。
    StreamWaitReadable {
        stream: V,
    },
    /// SPEC-1594：`environmentRead(name)`：环境变量值到同布局句柄，不存在为 -7。
    EnvironmentRead {
        name: L,
    },
    /// SPEC-1595：`fileMetadata(path, follow)`：路径 stat／lstat 到同布局句柄或负分类码（Long）。
    Metadata {
        path: L,
        follow: V,
    },
    /// SPEC-1595：`fileHandleMetadata(handle)`：借用凭据 fstat 到同布局句柄或负分类码（Long）。
    HandleMetadata {
        handle: L,
    },
    /// SPEC-1595：`directoryCreate(path, all)`：单级或逐级 mkdir，返回 0 或负分类码。
    DirectoryCreate {
        path: L,
        all: V,
    },
    /// SPEC-1600：`processInvocationName(unused)`：原始 argv[0] 到同布局句柄，不存在为 -7（Long）；
    /// 只有它要求 native 入口记录宿主 argc／argv。
    InvocationName {
        unused: V,
    },
    /// SPEC-1600：`processCurrentDirectory(unused)`：getcwd 结果到同布局句柄或负分类码（Long）。
    CurrentDirectory {
        unused: V,
    },
    /// STD-B1：`fileRemove(path)`：unlink，返回 0 或负分类码。
    Remove {
        path: L,
    },
    /// STD-B1：`fileRename(from, to, replace)`：原子重命名，返回 0 或负分类码。
    Rename {
        from: L,
        to: L,
        replace: V,
    },
    /// STD-B1：`fileCreate(path)`：独占新建文件，返回非负描述符或负分类码（Long）。
    Create {
        path: L,
    },
    /// SYS-OTHER：`fileCreateSymbolicLink(target, linkPath)`：创建符号链接，返回 0 或负分类码。
    CreateSymbolicLink {
        target: L,
        link_path: L,
    },
    /// SYS-PROC：`processStatus(argc, packed)`：posix_spawnp + waitpid（继承标准流），返回退出码、
    /// `1024 + sig` 或负分类码（Int）。
    ProcessStatus {
        argc: V,
        packed: L,
    },
    /// SYS-PROC：`processOutput(argc, packed, maxBytes)`：双管道捕获 stdout/stderr 到同布局句柄（Long）。
    ProcessOutput {
        argc: V,
        packed: L,
        limit: V,
    },
    /// SYS-PROC 第 3 步：`processStatusWith(packed)` 支持可选 cwd 与 env。
    ProcessStatusWith {
        packed: L,
    },
    /// SYS-PROC 第 3 步：`processOutputWith(packed, maxBytes)` 支持可选 cwd 与 env 并捕获输出。
    ProcessOutputWith {
        packed: L,
        limit: V,
    },
    /// STD-MAP：`fileMappingOpen(path)`：只读 `PROT_READ | MAP_PRIVATE` 打开并映射普通文件。
    MappingOpen {
        path: L,
    },
    /// STD-MAP：`fileMappingSize(slot)`：返回映射文件字节数（Long）。
    MappingSize {
        slot: V,
    },
    /// STD-MAP：`fileMappingReadSlice(slot, offset, count)`：有界复制一段映射字节到同布局句柄（Long）。
    MappingReadSlice {
        slot: V,
        offset: V,
        count: V,
    },
    /// STD-MAP：`fileMappingClose(slot)`：解除映射并释放控制块，返回 0 或负分类码。
    MappingClose {
        slot: V,
    },
}

impl<L: Copy, V: Copy> FileCall<L, V> {
    /// 按借用与值分别转换操作数，保持形态不变。
    pub(crate) fn try_map<L2, V2, E>(
        self,
        mut loan: impl FnMut(L) -> Result<L2, E>,
        mut value: impl FnMut(V) -> Result<V2, E>,
    ) -> Result<FileCall<L2, V2>, E> {
        Ok(match self {
            Self::Load { path, limit } => FileCall::Load {
                path: loan(path)?,
                limit: value(limit)?,
            },
            Self::LoadedSize { handle } => FileCall::LoadedSize {
                handle: value(handle)?,
            },
            Self::LoadedByte { handle, index } => FileCall::LoadedByte {
                handle: value(handle)?,
                index: value(index)?,
            },
            Self::Release { handle } => FileCall::Release {
                handle: value(handle)?,
            },
            Self::Write { path, bytes } => FileCall::Write {
                path: loan(path)?,
                bytes: loan(bytes)?,
            },
            Self::WriteAt {
                path,
                offset,
                bytes,
            } => FileCall::WriteAt {
                path: loan(path)?,
                offset: value(offset)?,
                bytes: loan(bytes)?,
            },
            Self::Sync { path } => FileCall::Sync { path: loan(path)? },
            Self::DirectorySync { path } => FileCall::DirectorySync { path: loan(path)? },
            Self::ReadLine { limit } => FileCall::ReadLine {
                limit: value(limit)?,
            },
            Self::DirectoryLoad { path, limit } => FileCall::DirectoryLoad {
                path: loan(path)?,
                limit: value(limit)?,
            },
            Self::ProcessExit { status } => FileCall::ProcessExit {
                status: value(status)?,
            },
            Self::TimeMonotonicNanos { unused } => FileCall::TimeMonotonicNanos {
                unused: value(unused)?,
            },
            Self::TimeWallNanos { unused } => FileCall::TimeWallNanos {
                unused: value(unused)?,
            },
            Self::TimeSleepNanos { nanos } => FileCall::TimeSleepNanos {
                nanos: value(nanos)?,
            },
            Self::SinkOpen { path, append } => FileCall::SinkOpen {
                path: loan(path)?,
                append: value(append)?,
            },
            Self::Adopt { descriptor } => FileCall::Adopt {
                descriptor: value(descriptor)?,
            },
            Self::SinkWrite { handle, bytes } => FileCall::SinkWrite {
                handle: loan(handle)?,
                bytes: loan(bytes)?,
            },
            Self::Close { handle } => FileCall::Close {
                handle: value(handle)?,
            },
            Self::SourceOpen { path } => FileCall::SourceOpen { path: loan(path)? },
            Self::ReadLink { path } => FileCall::ReadLink { path: loan(path)? },
            Self::SourceRead { handle, limit } => FileCall::SourceRead {
                handle: loan(handle)?,
                limit: value(limit)?,
            },
            Self::SourceReadAt {
                handle,
                offset,
                limit,
            } => FileCall::SourceReadAt {
                handle: loan(handle)?,
                offset: value(offset)?,
                limit: value(limit)?,
            },
            Self::SinkSync { handle } => FileCall::SinkSync {
                handle: loan(handle)?,
            },
            Self::StdinReadBytes { limit } => FileCall::StdinReadBytes {
                limit: value(limit)?,
            },
            Self::StreamInfo { stream } => FileCall::StreamInfo {
                stream: value(stream)?,
            },
            Self::StreamIsTerminal { stream } => FileCall::StreamIsTerminal {
                stream: value(stream)?,
            },
            Self::StreamTerminalSize { stream } => FileCall::StreamTerminalSize {
                stream: value(stream)?,
            },
            Self::StreamRawEnter { stream } => FileCall::StreamRawEnter {
                stream: value(stream)?,
            },
            Self::StreamRawRestore { stream, saved } => FileCall::StreamRawRestore {
                stream: value(stream)?,
                saved: value(saved)?,
            },
            Self::StreamWaitReadable { stream } => FileCall::StreamWaitReadable {
                stream: value(stream)?,
            },
            Self::EnvironmentRead { name } => FileCall::EnvironmentRead { name: loan(name)? },
            Self::Metadata { path, follow } => FileCall::Metadata {
                path: loan(path)?,
                follow: value(follow)?,
            },
            Self::HandleMetadata { handle } => FileCall::HandleMetadata {
                handle: loan(handle)?,
            },
            Self::DirectoryCreate { path, all } => FileCall::DirectoryCreate {
                path: loan(path)?,
                all: value(all)?,
            },
            Self::InvocationName { unused } => FileCall::InvocationName {
                unused: value(unused)?,
            },
            Self::CurrentDirectory { unused } => FileCall::CurrentDirectory {
                unused: value(unused)?,
            },
            Self::Remove { path } => FileCall::Remove { path: loan(path)? },
            Self::Rename { from, to, replace } => FileCall::Rename {
                from: loan(from)?,
                to: loan(to)?,
                replace: value(replace)?,
            },
            Self::Create { path } => FileCall::Create { path: loan(path)? },
            Self::CreateSymbolicLink { target, link_path } => FileCall::CreateSymbolicLink {
                target: loan(target)?,
                link_path: loan(link_path)?,
            },
            Self::ProcessStatus { argc, packed } => FileCall::ProcessStatus {
                argc: value(argc)?,
                packed: loan(packed)?,
            },
            Self::ProcessOutput {
                argc,
                packed,
                limit,
            } => FileCall::ProcessOutput {
                argc: value(argc)?,
                packed: loan(packed)?,
                limit: value(limit)?,
            },
            Self::ProcessStatusWith { packed } => FileCall::ProcessStatusWith {
                packed: loan(packed)?,
            },
            Self::ProcessOutputWith { packed, limit } => FileCall::ProcessOutputWith {
                packed: loan(packed)?,
                limit: value(limit)?,
            },
            Self::MappingOpen { path } => FileCall::MappingOpen { path: loan(path)? },
            Self::MappingSize { slot } => FileCall::MappingSize { slot: value(slot)? },
            Self::MappingReadSlice {
                slot,
                offset,
                count,
            } => FileCall::MappingReadSlice {
                slot: value(slot)?,
                offset: value(offset)?,
                count: value(count)?,
            },
            Self::MappingClose { slot } => FileCall::MappingClose { slot: value(slot)? },
        })
    }

    /// 被读取的 String 路径借用（若有；SPEC-1594 的环境变量名同样是 shared String loan）。
    pub(crate) const fn path(self) -> Option<L> {
        match self {
            Self::Load { path, .. }
            | Self::Write { path, .. }
            | Self::WriteAt { path, .. }
            | Self::Sync { path }
            | Self::DirectorySync { path }
            | Self::DirectoryLoad { path, .. }
            | Self::SinkOpen { path, .. }
            | Self::SourceOpen { path }
            | Self::ReadLink { path }
            | Self::Metadata { path, .. }
            | Self::DirectoryCreate { path, .. }
            | Self::Remove { path }
            | Self::Rename { from: path, .. }
            | Self::Create { path }
            | Self::CreateSymbolicLink { target: path, .. }
            | Self::EnvironmentRead { name: path }
            | Self::MappingOpen { path } => Some(path),
            _ => None,
        }
    }

    /// 被读取的 `Array<UByte>` 借用（若有）。
    pub(crate) const fn bytes(self) -> Option<L> {
        match self {
            Self::Write { bytes, .. }
            | Self::WriteAt { bytes, .. }
            | Self::SinkWrite { bytes, .. }
            | Self::ProcessStatus { packed: bytes, .. }
            | Self::ProcessOutput { packed: bytes, .. }
            | Self::ProcessStatusWith { packed: bytes }
            | Self::ProcessOutputWith { packed: bytes, .. } => Some(bytes),
            _ => None,
        }
    }

    /// SPEC-1593：共享借用的 `FileHandle`（若有）。
    pub(crate) const fn handle_loan(self) -> Option<L> {
        match self {
            Self::SinkWrite { handle, .. }
            | Self::SourceRead { handle, .. }
            | Self::SourceReadAt { handle, .. }
            | Self::SinkSync { handle }
            | Self::HandleMetadata { handle } => Some(handle),
            _ => None,
        }
    }

    /// 按 path（及 rename 的目标路径）、bytes、凭据的顺序列出全部借用操作数。
    pub(crate) fn loans(self) -> Vec<L> {
        let extra = match self {
            Self::Rename { to, .. } => Some(to),
            Self::CreateSymbolicLink { link_path, .. } => Some(link_path),
            _ => None,
        };
        self.path()
            .into_iter()
            .chain(extra)
            .chain(self.bytes())
            .chain(self.handle_loan())
            .collect()
    }

    /// SPEC-1593：被按值消费的 `FileHandle`（若有）。
    pub(crate) const fn consumed_handle(self) -> Option<V> {
        match self {
            Self::Close { handle } => Some(handle),
            _ => None,
        }
    }

    /// 值操作数，按源码实参顺序（含被消费的凭据）。
    pub(crate) fn values(self) -> Vec<V> {
        match self {
            Self::Load { limit, .. }
            | Self::ReadLine { limit }
            | Self::DirectoryLoad { limit, .. }
            | Self::SourceRead { limit, .. }
            | Self::StdinReadBytes { limit } => vec![limit],
            Self::SourceReadAt { offset, limit, .. } => vec![offset, limit],
            Self::SinkSync { .. } => vec![],
            Self::StreamInfo { stream }
            | Self::StreamIsTerminal { stream }
            | Self::StreamTerminalSize { stream }
            | Self::StreamRawEnter { stream }
            | Self::StreamWaitReadable { stream } => vec![stream],
            Self::StreamRawRestore { stream, saved } => vec![stream, saved],
            Self::InvocationName { unused } | Self::CurrentDirectory { unused } => vec![unused],
            Self::ProcessStatus { argc, .. } => vec![argc],
            Self::ProcessOutput { argc, limit, .. } => vec![argc, limit],
            Self::ProcessStatusWith { .. } => vec![],
            Self::ProcessOutputWith { limit, .. } => vec![limit],
            Self::LoadedSize { handle } | Self::Release { handle } => vec![handle],
            Self::ProcessExit { status } => vec![status],
            Self::TimeMonotonicNanos { unused } | Self::TimeWallNanos { unused } => vec![unused],
            Self::TimeSleepNanos { nanos } => vec![nanos],
            Self::LoadedByte { handle, index } => vec![handle, index],
            Self::WriteAt { offset, .. } => vec![offset],
            Self::SinkOpen { append, .. } => vec![append],
            Self::Metadata { follow, .. } => vec![follow],
            Self::DirectoryCreate { all, .. } => vec![all],
            Self::Rename { replace, .. } => vec![replace],
            Self::Adopt { descriptor } => vec![descriptor],
            Self::Close { handle } => vec![handle],
            Self::MappingSize { slot } | Self::MappingClose { slot } => vec![slot],
            Self::MappingReadSlice {
                slot,
                offset,
                count,
            } => vec![slot, offset, count],
            Self::Write { .. }
            | Self::Sync { .. }
            | Self::DirectorySync { .. }
            | Self::SinkWrite { .. }
            | Self::SourceOpen { .. }
            | Self::ReadLink { .. }
            | Self::HandleMetadata { .. }
            | Self::Remove { .. }
            | Self::Create { .. }
            | Self::CreateSymbolicLink { .. }
            | Self::EnvironmentRead { .. }
            | Self::MappingOpen { .. } => Vec::new(),
        }
    }

    #[cfg(test)]
    pub(crate) const fn render_name(self) -> &'static str {
        match self {
            Self::Load { .. } => "file.load ",
            Self::LoadedSize { .. } => "file.loaded_size ",
            Self::LoadedByte { .. } => "file.loaded_byte ",
            Self::Release { .. } => "file.release ",
            Self::Write { .. } => "file.write ",
            Self::ReadLine { .. } => "file.read_line ",
            Self::DirectoryLoad { .. } => "file.directory_load ",
            Self::ProcessExit { .. } => "file.process_exit ",
            Self::TimeMonotonicNanos { .. } => "time.monotonic_nanos ",
            Self::TimeWallNanos { .. } => "time.wall_nanos ",
            Self::TimeSleepNanos { .. } => "time.sleep_nanos ",
            Self::WriteAt { .. } => "file.write_at ",
            Self::Sync { .. } => "file.sync ",
            Self::DirectorySync { .. } => "file.directory_sync ",
            Self::SinkOpen { .. } => "file.sink_open ",
            Self::Adopt { .. } => "file.adopt ",
            Self::SinkWrite { .. } => "file.sink_write ",
            Self::Close { .. } => "file.close ",
            Self::SourceOpen { .. } => "file.source_open ",
            Self::ReadLink { .. } => "file.read_link ",
            Self::SourceRead { .. } => "file.source_read ",
            Self::SourceReadAt { .. } => "file.source_read_at ",
            Self::SinkSync { .. } => "file.sink_sync ",
            Self::StdinReadBytes { .. } => "file.stdin_read_bytes ",
            Self::StreamInfo { .. } => "file.stream_info ",
            Self::StreamIsTerminal { .. } => "file.stream_is_terminal ",
            Self::StreamTerminalSize { .. } => "file.stream_terminal_size ",
            Self::StreamRawEnter { .. } => "file.stream_raw_enter ",
            Self::StreamRawRestore { .. } => "file.stream_raw_restore ",
            Self::StreamWaitReadable { .. } => "file.stream_wait_readable ",
            Self::EnvironmentRead { .. } => "system.environment_read ",
            Self::Metadata { .. } => "file.metadata ",
            Self::HandleMetadata { .. } => "file.handle_metadata ",
            Self::DirectoryCreate { .. } => "file.directory_create ",
            Self::InvocationName { .. } => "system.invocation_name ",
            Self::CurrentDirectory { .. } => "system.current_directory ",
            Self::Remove { .. } => "file.remove ",
            Self::Rename { .. } => "file.rename ",
            Self::Create { .. } => "file.create ",
            Self::CreateSymbolicLink { .. } => "file.create_symbolic_link ",
            Self::ProcessStatus { .. } => "system.process_status ",
            Self::ProcessOutput { .. } => "system.process_output ",
            Self::ProcessStatusWith { .. } => "system.process_status_with ",
            Self::ProcessOutputWith { .. } => "system.process_output_with ",
            Self::MappingOpen { .. } => "file.mapping_open ",
            Self::MappingSize { .. } => "file.mapping_size ",
            Self::MappingReadSlice { .. } => "file.mapping_read_slice ",
            Self::MappingClose { .. } => "file.mapping_close ",
        }
    }

    /// 结果是否为 UByte。
    pub(crate) const fn returns_byte(self) -> bool {
        matches!(self, Self::LoadedByte { .. })
    }

    /// 结果是否为 Long（句柄或时钟纳秒）；除 `returns_byte` 外其余形态返回 Koven `Int`。
    pub(crate) const fn returns_handle(self) -> bool {
        matches!(
            self,
            Self::Load { .. }
                | Self::ReadLine { .. }
                | Self::DirectoryLoad { .. }
                | Self::TimeMonotonicNanos { .. }
                | Self::TimeWallNanos { .. }
                | Self::SinkOpen { .. }
                | Self::SourceOpen { .. }
                | Self::ReadLink { .. }
                | Self::SourceRead { .. }
                | Self::SourceReadAt { .. }
                | Self::StdinReadBytes { .. }
                | Self::StreamInfo { .. }
                | Self::StreamTerminalSize { .. }
                | Self::StreamRawEnter { .. }
                | Self::EnvironmentRead { .. }
                | Self::Metadata { .. }
                | Self::HandleMetadata { .. }
                | Self::InvocationName { .. }
                | Self::CurrentDirectory { .. }
                | Self::Create { .. }
                | Self::ProcessOutput { .. }
                | Self::ProcessOutputWith { .. }
                | Self::MappingOpen { .. }
                | Self::MappingSize { .. }
                | Self::MappingReadSlice { .. }
        )
    }

    /// 结果是否为 `FileHandle`（只有 `Adopt`）。
    pub(crate) const fn returns_file_handle(self) -> bool {
        matches!(self, Self::Adopt { .. })
    }
}

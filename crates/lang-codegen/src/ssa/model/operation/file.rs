//! SPEC-0926：`koven.io.File` 宿主原语在 SSA 中的操作数形态。
//!
//! `L` 是借用（refine 阶段为 slot，SSA 为 `LoanId`），`V` 是标量值。路径与写入字节
//! 只以 shared loan 读取；句柄是 Koven `Long`，上限与索引是 Koven `Int`。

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
        })
    }

    /// 被读取的 String 路径借用（若有）。
    pub(crate) const fn path(self) -> Option<L> {
        match self {
            Self::Load { path, .. }
            | Self::Write { path, .. }
            | Self::WriteAt { path, .. }
            | Self::Sync { path }
            | Self::DirectorySync { path }
            | Self::DirectoryLoad { path, .. } => Some(path),
            _ => None,
        }
    }

    /// 被读取的 `Array<UByte>` 借用（若有）。
    pub(crate) const fn bytes(self) -> Option<L> {
        match self {
            Self::Write { bytes, .. } | Self::WriteAt { bytes, .. } => Some(bytes),
            _ => None,
        }
    }

    /// 标量操作数，按源码实参顺序。
    pub(crate) fn values(self) -> Vec<V> {
        match self {
            Self::Load { limit, .. }
            | Self::ReadLine { limit }
            | Self::DirectoryLoad { limit, .. } => vec![limit],
            Self::LoadedSize { handle } | Self::Release { handle } => vec![handle],
            Self::ProcessExit { status } => vec![status],
            Self::TimeMonotonicNanos { unused } | Self::TimeWallNanos { unused } => vec![unused],
            Self::TimeSleepNanos { nanos } => vec![nanos],
            Self::LoadedByte { handle, index } => vec![handle, index],
            Self::WriteAt { offset, .. } => vec![offset],
            Self::Write { .. } | Self::Sync { .. } | Self::DirectorySync { .. } => Vec::new(),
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
        )
    }
}

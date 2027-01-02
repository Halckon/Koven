//! `FileOperation` 到 `FileCall` 的 SSA 构造辅助（自 `scalar_text.rs` 拆出以满足行数门禁）。
use lang_frontend::{source::Span, type_checking::FileOperation};

use super::Builder;
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::FileCall,
    refine::body::Slot,
};

impl Builder<'_, '_> {
    /// 按 `FileOperation` 的签名把实参 loan 排成 `FileCall`；形态不符即模型错误。
    pub(super) fn file_call(
        &mut self,
        operation: FileOperation,
        operands: &[Slot],
        span: Span,
    ) -> Result<FileCall<Slot, Slot>, LoweringError> {
        Ok(match (operation, operands) {
            (FileOperation::Load, [path, limit]) => FileCall::Load {
                path: *path,
                limit: self.text_index_slot(*limit, span)?,
            },
            (FileOperation::LoadedSize, [handle]) => FileCall::LoadedSize {
                handle: self.text_index_slot(*handle, span)?,
            },
            (FileOperation::LoadedByte, [handle, index]) => FileCall::LoadedByte {
                handle: self.text_index_slot(*handle, span)?,
                index: self.text_index_slot(*index, span)?,
            },
            (FileOperation::Release, [handle]) => FileCall::Release {
                handle: self.text_index_slot(*handle, span)?,
            },
            (FileOperation::Write, [path, bytes]) => FileCall::Write {
                path: *path,
                bytes: *bytes,
            },
            (FileOperation::WriteAt, [path, offset, bytes]) => FileCall::WriteAt {
                path: *path,
                offset: self.text_index_slot(*offset, span)?,
                bytes: *bytes,
            },
            (FileOperation::Sync, [path]) => FileCall::Sync { path: *path },
            (FileOperation::DirectorySync, [path]) => FileCall::DirectorySync { path: *path },
            (FileOperation::ReadLine, [limit]) => FileCall::ReadLine {
                limit: self.text_index_slot(*limit, span)?,
            },
            (FileOperation::DirectoryLoad, [path, limit]) => FileCall::DirectoryLoad {
                path: *path,
                limit: self.text_index_slot(*limit, span)?,
            },
            (FileOperation::ProcessExit, [status]) => FileCall::ProcessExit {
                status: self.text_index_slot(*status, span)?,
            },
            (FileOperation::TimeMonotonicNanos, [unused]) => FileCall::TimeMonotonicNanos {
                unused: self.text_index_slot(*unused, span)?,
            },
            (FileOperation::TimeWallNanos, [unused]) => FileCall::TimeWallNanos {
                unused: self.text_index_slot(*unused, span)?,
            },
            (FileOperation::TimeSleepNanos, [nanos]) => FileCall::TimeSleepNanos {
                nanos: self.text_index_slot(*nanos, span)?,
            },
            // SPEC-1593：append 与描述符读出为值；凭据以 shared loan 借给写入，`fileClose` 的凭据
            // 与 `netClose` 一样是按值交付的 owned slot。
            (FileOperation::SinkOpen, [path, append]) => FileCall::SinkOpen {
                path: *path,
                append: self.text_index_slot(*append, span)?,
            },
            (FileOperation::Adopt, [descriptor]) => FileCall::Adopt {
                descriptor: self.text_index_slot(*descriptor, span)?,
            },
            (FileOperation::SinkWrite, [handle, bytes]) => FileCall::SinkWrite {
                handle: *handle,
                bytes: *bytes,
            },
            (FileOperation::Close, [handle]) => FileCall::Close { handle: *handle },
            // SPEC-1594：凭据与名字以 shared loan 借用，上限与流编号读出为值。
            (FileOperation::SourceOpen, [path]) => FileCall::SourceOpen { path: *path },
            (FileOperation::ReadLink, [path]) => FileCall::ReadLink { path: *path },
            (FileOperation::SourceRead, [handle, limit]) => FileCall::SourceRead {
                handle: *handle,
                limit: self.text_index_slot(*limit, span)?,
            },
            (FileOperation::SourceReadAt, [handle, offset, limit]) => FileCall::SourceReadAt {
                handle: *handle,
                offset: self.text_index_slot(*offset, span)?,
                limit: self.text_index_slot(*limit, span)?,
            },
            (FileOperation::SinkSync, [handle]) => FileCall::SinkSync { handle: *handle },
            (FileOperation::StdinReadBytes, [limit]) => FileCall::StdinReadBytes {
                limit: self.text_index_slot(*limit, span)?,
            },
            (FileOperation::StreamInfo, [stream]) => FileCall::StreamInfo {
                stream: self.text_index_slot(*stream, span)?,
            },
            (FileOperation::StreamIsTerminal, [stream]) => FileCall::StreamIsTerminal {
                stream: self.text_index_slot(*stream, span)?,
            },
            (FileOperation::StreamTerminalSize, [stream]) => FileCall::StreamTerminalSize {
                stream: self.text_index_slot(*stream, span)?,
            },
            (FileOperation::StreamRawEnter, [stream]) => FileCall::StreamRawEnter {
                stream: self.text_index_slot(*stream, span)?,
            },
            (FileOperation::StreamRawRestore, [stream, saved]) => FileCall::StreamRawRestore {
                stream: self.text_index_slot(*stream, span)?,
                saved: self.text_index_slot(*saved, span)?,
            },
            (FileOperation::StreamWaitReadable, [stream]) => FileCall::StreamWaitReadable {
                stream: self.text_index_slot(*stream, span)?,
            },
            (FileOperation::EnvironmentRead, [name]) => FileCall::EnvironmentRead { name: *name },
            // SPEC-1600：占位实参读出为值。
            (FileOperation::ProcessInvocationName, [unused]) => FileCall::InvocationName {
                unused: self.text_index_slot(*unused, span)?,
            },
            (FileOperation::ProcessCurrentDirectory, [unused]) => FileCall::CurrentDirectory {
                unused: self.text_index_slot(*unused, span)?,
            },
            (FileOperation::ProcessStatus, [argc, packed]) => FileCall::ProcessStatus {
                argc: self.text_index_slot(*argc, span)?,
                packed: *packed,
            },
            (FileOperation::ProcessOutput, [argc, packed, limit]) => FileCall::ProcessOutput {
                argc: self.text_index_slot(*argc, span)?,
                packed: *packed,
                limit: self.text_index_slot(*limit, span)?,
            },
            (FileOperation::ProcessStatusWith, [packed]) => {
                FileCall::ProcessStatusWith { packed: *packed }
            }
            (FileOperation::ProcessOutputWith, [packed, limit]) => FileCall::ProcessOutputWith {
                packed: *packed,
                limit: self.text_index_slot(*limit, span)?,
            },
            // SPEC-1595：路径与凭据以 shared loan 借用，follow／all 标志读出为值。
            (FileOperation::Metadata, [path, follow]) => FileCall::Metadata {
                path: *path,
                follow: self.text_index_slot(*follow, span)?,
            },
            (FileOperation::HandleMetadata, [handle]) => {
                FileCall::HandleMetadata { handle: *handle }
            }
            (FileOperation::DirectoryCreate, [path, all]) => FileCall::DirectoryCreate {
                path: *path,
                all: self.text_index_slot(*all, span)?,
            },
            (FileOperation::Remove, [path]) => FileCall::Remove { path: *path },
            (FileOperation::Rename, [from, to, replace]) => FileCall::Rename {
                from: *from,
                to: *to,
                replace: self.text_index_slot(*replace, span)?,
            },
            (FileOperation::Create, [path]) => FileCall::Create { path: *path },
            (FileOperation::CreateSymbolicLink, [target, link_path]) => {
                FileCall::CreateSymbolicLink {
                    target: *target,
                    link_path: *link_path,
                }
            }
            // STD-MAP：只读 FileMapping 原语。
            (FileOperation::MappingOpen, [path]) => FileCall::MappingOpen { path: *path },
            (FileOperation::MappingSize, [slot]) => FileCall::MappingSize {
                slot: self.text_index_slot(*slot, span)?,
            },
            (FileOperation::MappingReadSlice, [slot, offset, count]) => {
                FileCall::MappingReadSlice {
                    slot: self.text_index_slot(*slot, span)?,
                    offset: self.text_index_slot(*offset, span)?,
                    count: self.text_index_slot(*count, span)?,
                }
            }
            (FileOperation::MappingClose, [slot]) => FileCall::MappingClose {
                slot: self.text_index_slot(*slot, span)?,
            },
            _ => return Err(error(LoweringErrorKind::InvalidModel, span)),
        })
    }
}
